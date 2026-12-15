//! Embedded theme assets so a standalone `darky-legacy` binary (copied outside
//! the repository) can still install and switch every theme.

pub const PROFILE: &str = include_str!("../../../legacy/Darky.profile");

pub const THEMES: [(&str, &str); 8] = [
    (
        "DarkyBlue.colorscheme",
        include_str!("../../../legacy/themes/DarkyBlue.colorscheme"),
    ),
    (
        "DarkyBlueLight.colorscheme",
        include_str!("../../../legacy/themes/DarkyBlueLight.colorscheme"),
    ),
    (
        "DarkyGreen.colorscheme",
        include_str!("../../../legacy/themes/DarkyGreen.colorscheme"),
    ),
    (
        "DarkyGreenLight.colorscheme",
        include_str!("../../../legacy/themes/DarkyGreenLight.colorscheme"),
    ),
    (
        "DarkyOrange.colorscheme",
        include_str!("../../../legacy/themes/DarkyOrange.colorscheme"),
    ),
    (
        "DarkyOrangeLight.colorscheme",
        include_str!("../../../legacy/themes/DarkyOrangeLight.colorscheme"),
    ),
    (
        "DarkyPurple.colorscheme",
        include_str!("../../../legacy/themes/DarkyPurple.colorscheme"),
    ),
    (
        "DarkyPurpleLight.colorscheme",
        include_str!("../../../legacy/themes/DarkyPurpleLight.colorscheme"),
    ),
];

pub fn theme(name: &str) -> Option<&'static str> {
    THEMES
        .iter()
        .find(|(file, _)| *file == name)
        .map(|(_, body)| *body)
}
