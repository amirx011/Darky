use darky_legacy::{distro, extras, install, uninstall};
use std::path::Path;

fn main() {
    let raw: Vec<String> = std::env::args().collect();
    let argv0 = raw
        .first()
        .cloned()
        .unwrap_or_else(|| "darky-legacy".into());
    let base = Path::new(&argv0)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("darky-legacy")
        .to_string();
    let args: Vec<String> = raw.into_iter().skip(1).collect();

    // Installed as `darky-theme`: act as the theme switcher / watcher.
    if base == "darky-theme" {
        std::process::exit(match args.first().map(String::as_str) {
            Some("watch") => extras::watch_loop(),
            _ => extras::theme_cli(&args),
        });
    }

    let code = match args.first().map(String::as_str) {
        Some("__test") => {
            // The hidden test harness answers yes to confirmation prompts.
            std::env::set_var("DARKY_TEST_ASSUME_YES", "1");
            darky_legacy::test_support::dispatch(&args[1..])
        }
        Some("__distro-detect") => match distro::detect_distro() {
            Ok(m) => {
                println!("{m}");
                0
            }
            Err(e) => {
                eprintln!("{e}");
                1
            }
        },
        Some("__pkg-name") => {
            if args.len() < 3 {
                2
            } else {
                println!("{}", distro::darky_pkg_name(&args[1], &args[2]));
                0
            }
        }
        Some("__font-pkg") => {
            if args.len() < 2 {
                2
            } else {
                println!("{}", distro::font_package_name(&args[1]));
                0
            }
        }
        Some("__install-pkg") => {
            if args.len() < 3 {
                2
            } else if distro::install_pkg_silent(&args[1], &args[2]) {
                0
            } else {
                1
            }
        }
        Some("__nix-missing") => {
            println!("{}", distro::nix_missing().join(" "));
            0
        }
        Some("__remove-pkg") => {
            if args.len() < 3 {
                2
            } else if distro::remove_pkg(&args[1], &args[2]) {
                0
            } else {
                1
            }
        }
        Some("__pkg-installed") => {
            if args.len() < 3 {
                2
            } else if distro::pkg_installed(&args[1], &args[2]) {
                0
            } else {
                1
            }
        }
        Some("__uninstall-pkg-name") => {
            if args.len() < 3 {
                2
            } else {
                println!("{}", distro::uninstall_pkg_name(&args[1], &args[2]));
                0
            }
        }
        Some("install") => install::install_main(&args[1..]),
        Some("uninstall") => uninstall::uninstall_main(&args[1..]),
        Some("theme") | Some("use") | Some("list") | Some("ls") => extras::theme_cli(&args),
        Some("watch") => extras::watch_loop(),
        Some("help") | Some("-h") | Some("--help") => {
            println!("Darky legacy theme ecosystem");
            println!();
            println!("Usage:");
            println!("  darky-legacy install [options]   install themes and shell integration");
            println!("  darky-legacy uninstall [options] restore the previous terminal setup");
            println!(
                "  darky-legacy theme <command>     theme switcher (installed as darky-theme)"
            );
            println!("  darky-legacy watch               background desktop light/dark watcher");
            println!();
            install::usage();
            0
        }
        Some("version") | Some("--version") | Some("-V") => {
            println!("darky-legacy {}", env!("CARGO_PKG_VERSION"));
            0
        }
        _ => install::install_main(&args),
    };
    std::process::exit(code);
}
