/*
 * Darky Android guest helper.
 *
 * Small static client installed inside the bundled Debian rootfs as
 * /usr/local/bin/darky. It forwards app-level commands (opening URLs,
 * clipboard access, storage refresh and wake locks) to the Darky process
 * over the Unix socket named by DARKY_ANDROID_SOCKET.
 */
#define _POSIX_C_SOURCE 200809L

#include <errno.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <unistd.h>

#define DEFAULT_SOCKET_PATH "/run/darky/am.sock"
#define MAX_RESPONSE_BYTES (32u * 1024u * 1024u)

struct buffer {
    char *data;
    size_t len;
    size_t cap;
};

static void buffer_free(struct buffer *buffer) {
    free(buffer->data);
    buffer->data = NULL;
    buffer->len = 0;
    buffer->cap = 0;
}

static int buffer_reserve(struct buffer *buffer, size_t extra) {
    if (extra > SIZE_MAX - buffer->len - 1) {
        return -1;
    }
    size_t needed = buffer->len + extra + 1;
    if (needed <= buffer->cap) {
        return 0;
    }
    size_t next = buffer->cap ? buffer->cap : 128;
    while (next < needed) {
        if (next > SIZE_MAX / 2) {
            next = needed;
            break;
        }
        next *= 2;
    }
    char *grown = realloc(buffer->data, next);
    if (!grown) {
        return -1;
    }
    buffer->data = grown;
    buffer->cap = next;
    return 0;
}

static int buffer_append(struct buffer *buffer, const char *data, size_t len) {
    if (buffer_reserve(buffer, len) != 0) {
        return -1;
    }
    memcpy(buffer->data + buffer->len, data, len);
    buffer->len += len;
    buffer->data[buffer->len] = '\0';
    return 0;
}

/*
 * The app-side parser understands POSIX-like shell words. Always wrapping an
 * argument in double quotes keeps spaces, newlines and quotes intact; only
 * backslash, double quote, dollar and backtick need escaping there.
 */
static int buffer_append_quoted(struct buffer *buffer, const char *arg) {
    if (buffer_append(buffer, "\"", 1) != 0) {
        return -1;
    }
    for (const unsigned char *cursor = (const unsigned char *)arg; *cursor;
         cursor++) {
        unsigned char value = *cursor;
        if (value == '\\' || value == '"' || value == '$' || value == '`') {
            char escaped[2] = {'\\', (char)value};
            if (buffer_append(buffer, escaped, sizeof(escaped)) != 0) {
                return -1;
            }
        } else {
            char literal = (char)value;
            if (buffer_append(buffer, &literal, 1) != 0) {
                return -1;
            }
        }
    }
    return buffer_append(buffer, "\"", 1);
}

static const char *base_name(const char *path) {
    const char *slash = strrchr(path, '/');
    return slash ? slash + 1 : path;
}

static int write_all(int fd, const char *data, size_t len) {
    size_t offset = 0;
    while (offset < len) {
        ssize_t written = write(fd, data + offset, len - offset);
        if (written < 0) {
            if (errno == EINTR) {
                continue;
            }
            return -1;
        }
        if (written == 0) {
            errno = EIO;
            return -1;
        }
        offset += (size_t)written;
    }
    return 0;
}

static int connect_helper(const char *path) {
    struct sockaddr_un address;
    memset(&address, 0, sizeof(address));
    address.sun_family = AF_UNIX;
    if (strlen(path) >= sizeof(address.sun_path)) {
        errno = ENAMETOOLONG;
        return -1;
    }
    strcpy(address.sun_path, path);

    int fd = socket(AF_UNIX, SOCK_STREAM, 0);
    if (fd < 0) {
        return -1;
    }
    while (connect(fd, (struct sockaddr *)&address, sizeof(address)) != 0) {
        if (errno == EINTR) {
            continue;
        }
        int saved = errno;
        close(fd);
        errno = saved;
        return -1;
    }
    return fd;
}

static int read_response(int fd, struct buffer *response) {
    char chunk[8192];
    for (;;) {
        ssize_t count = read(fd, chunk, sizeof(chunk));
        if (count < 0) {
            if (errno == EINTR) {
                continue;
            }
            return -1;
        }
        if (count == 0) {
            return 0;
        }
        if ((size_t)count > MAX_RESPONSE_BYTES - response->len) {
            errno = EFBIG;
            return -1;
        }
        if (buffer_append(response, chunk, (size_t)count) != 0) {
            errno = ENOMEM;
            return -1;
        }
    }
}

int main(int argc, char **argv) {
    const char *program = argc > 0 && argv[0] && argv[0][0] ? base_name(argv[0])
                                                            : "darky";
    const char *command = NULL;
    int first_arg = 1;

    if (strcmp(program, "darky") == 0) {
        if (argc < 2) {
            fprintf(stderr,
                    "Darky helper: missing command (try: darky help)\n");
            return 2;
        }
        command = argv[1];
        first_arg = 2;
    } else if (strncmp(program, "darky-", 6) == 0 && program[6] != '\0') {
        command = program + 6;
        first_arg = 1;
    } else {
        fprintf(stderr, "Darky helper: unsupported invocation name: %s\n",
                program);
        return 2;
    }

    struct buffer request = {0};
    if (buffer_append_quoted(&request, command) != 0) {
        fputs("Darky helper: out of memory\n", stderr);
        buffer_free(&request);
        return 1;
    }
    for (int index = first_arg; index < argc; index++) {
        if (buffer_append(&request, " ", 1) != 0 ||
            buffer_append_quoted(&request, argv[index]) != 0) {
            fputs("Darky helper: out of memory\n", stderr);
            buffer_free(&request);
            return 1;
        }
    }
    if (buffer_reserve(&request, 1) != 0) {
        fputs("Darky helper: out of memory\n", stderr);
        buffer_free(&request);
        return 1;
    }
    /* The request is one NUL-terminated command line. */
    request.data[request.len++] = '\0';

    const char *socket_path = getenv("DARKY_ANDROID_SOCKET");
    if (!socket_path || socket_path[0] == '\0') {
        socket_path = DEFAULT_SOCKET_PATH;
    }

    signal(SIGPIPE, SIG_IGN);
    int fd = connect_helper(socket_path);
    if (fd < 0) {
        fprintf(stderr, "Darky helper: cannot connect to %s: %s\n",
                socket_path, strerror(errno));
        buffer_free(&request);
        return 1;
    }
    if (write_all(fd, request.data, request.len) != 0) {
        fprintf(stderr, "Darky helper: cannot send request: %s\n",
                strerror(errno));
        close(fd);
        buffer_free(&request);
        return 1;
    }
    buffer_free(&request);

    struct buffer response = {0};
    if (read_response(fd, &response) != 0) {
        fprintf(stderr, "Darky helper: cannot read response: %s\n",
                strerror(errno));
        close(fd);
        buffer_free(&response);
        return 1;
    }
    close(fd);
    if (response.data == NULL) {
        response.data = calloc(1, 1);
        if (!response.data) {
            fputs("Darky helper: out of memory\n", stderr);
            return 1;
        }
    }

    char *first_nul = memchr(response.data, '\0', response.len);
    if (first_nul == NULL) {
        fputs("Darky helper: malformed response from app\n", stderr);
        buffer_free(&response);
        return 1;
    }
    char *second_nul =
        memchr(first_nul + 1, '\0', response.len - (size_t)(first_nul + 1 - response.data));
    if (second_nul == NULL) {
        fputs("Darky helper: malformed response from app\n", stderr);
        buffer_free(&response);
        return 1;
    }

    errno = 0;
    char *end = NULL;
    long exit_code = strtol(response.data, &end, 10);
    if (errno != 0 || end != first_nul || exit_code < 0 || exit_code > 255) {
        fputs("Darky helper: invalid exit status from app\n", stderr);
        buffer_free(&response);
        return 1;
    }

    const char *stdout_data = first_nul + 1;
    size_t stdout_len = (size_t)(second_nul - stdout_data);
    const char *stderr_data = second_nul + 1;
    size_t stderr_len =
        response.len - (size_t)(stderr_data - response.data);
    if (stdout_len > 0 && write_all(STDOUT_FILENO, stdout_data, stdout_len) != 0) {
        fprintf(stderr, "Darky helper: cannot write stdout: %s\n",
                strerror(errno));
        buffer_free(&response);
        return 1;
    }
    if (stderr_len > 0 && write_all(STDERR_FILENO, stderr_data, stderr_len) != 0) {
        buffer_free(&response);
        return 1;
    }
    buffer_free(&response);
    return (int)exit_code;
}
