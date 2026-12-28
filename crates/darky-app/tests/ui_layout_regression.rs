//! Headless UI/UX and geometry regression suite (QA-2).
//!
//! Runs the real `FrameBuilder` across a viewport/language matrix without a
//! GPU or windowing system, asserting layering, layout, input and BiDi
//! invariants that previously regressed.

use darky_app::i18n::{messages, Lang};
use darky_app::ui::{
    compute_layout, FrameBuilder, FrameOverlays, HitAction, Insets, MeasureCache, PaletteOverlay,
    PaneView, Rect, SearchOverlay, SettingsTab, TextMeasure, UiState,
};
use darky_app::{build_key_input, TabInfo};
use darky_render::theme::resolve_theme;
use darky_render::{Config, FontFamily, PresetFile, Scene, TextItem, ThemeDef};
use darky_term::Terminal;

struct HeadlessMeasure;

impl TextMeasure for HeadlessMeasure {
    fn family_name(&self, family: FontFamily) -> String {
        match family {
            FontFamily::Mono => "monospace".to_string(),
            FontFamily::Ui => "ui".to_string(),
        }
    }

    fn measure_text(&mut self, text: &str, _family: FontFamily, font_size: f32) -> f32 {
        text.chars().count() as f32 * font_size * 0.55
    }
}

#[allow(clippy::too_many_arguments)]
fn build_scene(
    width: f32,
    height: f32,
    lang: Lang,
    config: &Config,
    presets: &PresetFile,
    theme: &ThemeDef,
    ui: &mut UiState,
    tabs: &[TabInfo<'_>],
    active: usize,
    panes: &[PaneView<'_>],
    overlays: FrameOverlays<'_>,
) -> Scene {
    let mut renderer = HeadlessMeasure;
    let mut scene = Scene::new();
    let mut cache = MeasureCache::default();
    let layout = compute_layout(
        &mut renderer,
        width,
        height,
        1.0,
        config,
        ui.settings_open,
        matches!(lang, Lang::Fa),
        Insets::default(),
    );
    FrameBuilder::new(
        &mut renderer,
        &mut scene,
        &mut cache,
        layout,
        lang,
        config,
        presets,
        theme,
        ui,
        tabs,
        active,
        panes,
        false,
        overlays,
    )
    .build();
    scene
}

fn empty_overlays<'a>() -> FrameOverlays<'a> {
    FrameOverlays {
        search: None,
        palette: None,
        paste_confirm: false,
        search_matches: &[],
        search_current: None,
        split_handles: &[],
    }
}

fn has_text(items: &[TextItem], needle: &str) -> bool {
    items
        .iter()
        .any(|item| item.spans.iter().any(|span| span.text.contains(needle)))
}

fn text_item<'a>(items: &'a [TextItem], needle: &str) -> &'a TextItem {
    items
        .iter()
        .find(|item| item.spans.iter().any(|span| span.text.contains(needle)))
        .unwrap_or_else(|| panic!("missing text {needle:?}"))
}

const VIEWPORTS: [(f32, f32); 3] = [(400.0, 400.0), (800.0, 600.0), (1920.0, 1080.0)];
const LANGS: [Lang; 2] = [Lang::En, Lang::Fa];

#[test]
fn overlay_layers_and_palette_footer_hold_across_matrix() {
    let presets = darky_render::presets();
    for (width, height) in VIEWPORTS {
        for lang in LANGS {
            let config = Config::defaults(&presets);
            let theme = resolve_theme(&presets, &config.theme, "dark", None).expect("theme");
            let title = "darky";
            let tabs = [TabInfo { title, cwd: "/" }];
            let items: Vec<String> = (0..12).map(|i| format!("item-{i}")).collect();
            let mut ui = UiState {
                settings_open: true,
                theme_menu_open: true,
                toast: Some(("toast-marker".to_string(), false)),
                ..Default::default()
            };
            // First pass finds a top-bar hover target for the tooltip pass.
            let probe = build_scene(
                width,
                height,
                lang,
                &config,
                &presets,
                theme,
                &mut ui,
                &tabs,
                0,
                &[],
                empty_overlays(),
            );
            let _ = probe;
            let close_tab = ui
                .hits
                .iter()
                .find(|hit| matches!(hit.action, HitAction::CloseTab(0)))
                .map(|hit| hit.rect)
                .expect("tab close button");
            ui.hover = Some((close_tab.center_x(), close_tab.center_y()));
            let overlays = FrameOverlays {
                search: None,
                palette: Some(PaletteOverlay {
                    query: "needle-query".to_string(),
                    items,
                    selected: 7,
                }),
                paste_confirm: true,
                search_matches: &[],
                search_current: None,
                split_handles: &[],
            };
            let scene = build_scene(
                width,
                height,
                lang,
                &config,
                &presets,
                theme,
                &mut ui,
                &tabs,
                0,
                &[],
                overlays,
            );
            let purple_label = darky_app::i18n::theme_label(
                lang,
                "purple",
                presets
                    .themes
                    .get("purple")
                    .map(|t| t.name.as_str())
                    .unwrap_or("purple"),
            );
            assert!(
                has_text(&scene.overlay_texts, &purple_label),
                "theme dropdown text {purple_label:?} missing from overlay layer at {width}x{height} {lang:?}"
            );
            assert!(
                !has_text(&scene.ui_texts, &purple_label),
                "theme dropdown leaked into ui_texts at {width}x{height} {lang:?}"
            );
            let tooltip = messages(lang).close_tab;
            assert!(
                !has_text(&scene.top_overlay_texts, tooltip)
                    && !has_text(&scene.overlay_texts, tooltip),
                "background tooltip must be suppressed while palette/modal is open at {width}x{height} {lang:?}"
            );
            assert!(
                !has_text(&scene.ui_texts, tooltip),
                "tooltip leaked into ui_texts at {width}x{height} {lang:?}"
            );
            assert!(
                has_text(&scene.overlay_texts, "needle-query"),
                "palette query missing from overlay layer at {width}x{height} {lang:?}"
            );
            assert!(
                !has_text(&scene.top_overlay_texts, "needle-query"),
                "palette query leaked into top overlay layer at {width}x{height} {lang:?}"
            );
            assert!(
                has_text(&scene.top_overlay_texts, "toast-marker"),
                "toast missing from top overlay layer at {width}x{height} {lang:?}"
            );
            for marker in ["needle-query", "toast-marker"] {
                assert!(
                    !has_text(&scene.ui_texts, marker),
                    "{marker} leaked into ui_texts at {width}x{height} {lang:?}"
                );
            }
            let paste_title = messages(lang).paste_title;
            assert!(
                has_text(&scene.overlay_texts, paste_title),
                "paste modal missing from overlay layer at {width}x{height} {lang:?}"
            );
            assert!(
                !has_text(&scene.ui_texts, paste_title),
                "paste modal leaked into ui_texts at {width}x{height} {lang:?}"
            );
            // Modals must be painted after dropdowns, and tooltip/toast get a
            // separate top pass after every lower overlay's text.
            let index_in = |items: &[TextItem], needle: &str| {
                items
                    .iter()
                    .position(|item| item.spans.iter().any(|span| span.text.contains(needle)))
                    .unwrap_or_else(|| panic!("missing text {needle:?}"))
            };
            let dropdown_idx = index_in(&scene.overlay_texts, &purple_label);
            let palette_idx = index_in(&scene.overlay_texts, "needle-query");
            let paste_idx = index_in(&scene.overlay_texts, paste_title);
            let toast_idx = index_in(&scene.top_overlay_texts, "toast-marker");
            assert!(
                dropdown_idx < palette_idx
                    && palette_idx < paste_idx
                    && paste_idx < scene.overlay_texts.len(),
                "overlay paint order wrong at {width}x{height} {lang:?}: \
                 dropdown {dropdown_idx}, palette {palette_idx}, paste {paste_idx}"
            );
            assert!(
                toast_idx == 0,
                "toast should be the only top overlay text while modals suppress hover at {width}x{height} {lang:?}, got {toast_idx}"
            );
            let item7 = text_item(&scene.overlay_texts, "item-7");
            let footer = scene
                .overlay_texts
                .iter()
                .find(|item| item.spans.iter().any(|span| span.text.contains("/ 12")))
                .expect("palette footer");
            assert!(
                item7.y + item7.line_height <= footer.y + 0.01,
                "palette item 8 overlaps footer at {width}x{height} {lang:?}: \
                 item bottom {} footer y {}",
                item7.y + item7.line_height,
                footer.y
            );

            let hovered = build_scene(
                width,
                height,
                lang,
                &config,
                &presets,
                theme,
                &mut ui,
                &tabs,
                0,
                &[],
                empty_overlays(),
            );
            let tooltip_idx = index_in(&hovered.top_overlay_texts, tooltip);
            let toast_idx = index_in(&hovered.top_overlay_texts, "toast-marker");
            assert!(
                tooltip_idx < toast_idx,
                "top overlay paint order wrong at {width}x{height} {lang:?}: \
                 tooltip {tooltip_idx}, toast {toast_idx}"
            );
            assert!(
                !has_text(&hovered.overlay_texts, tooltip),
                "tooltip leaked into lower overlay texts at {width}x{height} {lang:?}"
            );
        }
    }
}

#[test]
fn starship_dropdown_clamps_to_400px_viewport_and_scrolls_to_item_12() {
    let presets = darky_render::presets();
    let config = Config::defaults(&presets);
    let theme = resolve_theme(&presets, &config.theme, "dark", None).expect("theme");
    let title = "darky";
    let tabs = [TabInfo { title, cwd: "/" }];
    let mut ui = UiState {
        settings_open: true,
        settings_tab: SettingsTab::Terminal,
        starship_menu_open: true,
        ..Default::default()
    };
    let _ = build_scene(
        400.0,
        400.0,
        Lang::En,
        &config,
        &presets,
        theme,
        &mut ui,
        &tabs,
        0,
        &[],
        empty_overlays(),
    );
    assert!(
        ui.max_dropdown_scroll > 0.0,
        "12-item Starship menu must scroll in a 400px viewport"
    );
    ui.dropdown_scroll = ui.max_dropdown_scroll;
    let _ = build_scene(
        400.0,
        400.0,
        Lang::En,
        &config,
        &presets,
        theme,
        &mut ui,
        &tabs,
        0,
        &[],
        empty_overlays(),
    );
    let find = |id: &str| {
        ui.hits
            .iter()
            .find(|hit| matches!(&hit.action, HitAction::StarshipPick(item) if item == id))
    };
    let last = find("darky-rose-light").expect("last Starship item must be reachable");
    assert!(
        last.rect.y >= 0.0 && last.rect.bottom() <= 400.0,
        "last item outside viewport: {:?}",
        last.rect
    );
    assert!(
        find("darky-blue").is_none(),
        "first item should have scrolled out of the menu"
    );
    for hit in &ui.hits {
        if matches!(hit.action, HitAction::StarshipPick(_)) {
            assert!(hit.rect.y >= 0.0 && hit.rect.bottom() <= 400.0);
        }
    }
}

#[test]
fn overflowing_tabs_keep_active_tab_visible_in_ltr_and_rtl() {
    let presets = darky_render::presets();
    let config = Config::defaults(&presets);
    let theme = resolve_theme(&presets, &config.theme, "dark", None).expect("theme");
    let titles: Vec<String> = (0..14).map(|i| format!("long-tab-title-{i}")).collect();
    let tabs: Vec<TabInfo<'_>> = titles
        .iter()
        .map(|title| TabInfo {
            title: title.as_str(),
            cwd: "/",
        })
        .collect();
    for lang in LANGS {
        let mut ui = UiState::default();
        let _ = build_scene(
            400.0,
            300.0,
            lang,
            &config,
            &presets,
            theme,
            &mut ui,
            &tabs,
            13,
            &[],
            empty_overlays(),
        );
        let select_tabs: Vec<_> = ui
            .hits
            .iter()
            .filter(|hit| matches!(hit.action, HitAction::SelectTab(_)))
            .collect();
        assert!(
            select_tabs.len() < tabs.len(),
            "tabs should overflow at 400px width ({lang:?})"
        );
        let active = ui
            .hits
            .iter()
            .find(|hit| matches!(hit.action, HitAction::SelectTab(13)))
            .unwrap_or_else(|| panic!("active tab hidden in {lang:?}"));
        assert!(active.rect.w > 0.0);
        assert!(
            active.rect.x >= 0.0 && active.rect.right() <= 400.0,
            "active tab outside window: {:?}",
            active.rect
        );
    }
}

#[test]
fn close_pane_never_overlaps_scrollbar_track_at_padding_0_to_8() {
    let presets = darky_render::presets();
    let theme = resolve_theme(&presets, "blue", "dark", None).expect("theme");
    let mut term = Terminal::new(20, 3, 100);
    term.feed(b"one\r\ntwo\r\nthree\r\nfour\r\nfive\r\nsix");
    assert!(term.max_scroll_offset() > 0);
    let tabs = [
        TabInfo {
            title: "one",
            cwd: "/",
        },
        TabInfo {
            title: "two",
            cwd: "/",
        },
    ];
    let pane_rects = [
        Rect::new(20.0, 100.0, 180.0, 220.0),
        Rect::new(210.0, 100.0, 180.0, 220.0),
    ];
    for pad in 0..=8 {
        let mut config = Config::defaults(&presets);
        config.padding = pad as f32;
        let mut ui = UiState::default();
        let panes = [
            PaneView {
                tab_id: 0,
                group: 1,
                cwd: "/",
                term: &term,
                rect: pane_rects[0],
                selection: None,
                focused: true,
            },
            PaneView {
                tab_id: 1,
                group: 1,
                cwd: "/",
                term: &term,
                rect: pane_rects[1],
                selection: None,
                focused: false,
            },
        ];
        let _ = build_scene(
            600.0,
            400.0,
            Lang::En,
            &config,
            &presets,
            theme,
            &mut ui,
            &tabs,
            0,
            &panes,
            empty_overlays(),
        );
        for pane in &panes {
            let button = ui
                .hits
                .iter()
                .find(|hit| matches!(hit.action, HitAction::ClosePane(id) if id == pane.tab_id))
                .expect("close pane hit");
            let track = ui
                .scrollbars
                .iter()
                .find(|bar| bar.tab_id == pane.tab_id)
                .expect("scrollbar track");
            assert!(
                !button.rect.intersects(&track.track),
                "padding {pad}: close {:?} overlaps scrollbar {:?}",
                button.rect,
                track.track
            );
        }
    }
}

#[test]
fn rtl_multiword_phrase_stays_in_one_text_run() {
    let presets = darky_render::presets();
    let config = Config::defaults(&presets);
    let theme = resolve_theme(&presets, &config.theme, "dark", None).expect("theme");
    let mut term = Terminal::new(20, 3, 100);
    term.feed("سلام دنیا".as_bytes());
    let title = "darky";
    let tabs = [TabInfo { title, cwd: "/" }];
    let panes = [PaneView {
        tab_id: 0,
        group: 0,
        cwd: "/",
        term: &term,
        rect: Rect::new(0.0, 74.0, 800.0, 400.0),
        selection: None,
        focused: true,
    }];
    let mut ui = UiState::default();
    let scene = build_scene(
        800.0,
        500.0,
        Lang::Fa,
        &config,
        &presets,
        theme,
        &mut ui,
        &tabs,
        0,
        &panes,
        empty_overlays(),
    );
    let matches: Vec<&TextItem> = scene
        .texts
        .iter()
        .filter(|item| {
            item.spans
                .iter()
                .any(|span| span.text.contains("سلام") || span.text.contains("دنیا"))
        })
        .collect();
    assert_eq!(
        matches.len(),
        1,
        "Persian phrase split into separate runs: {:?}",
        matches.iter().map(|i| &i.spans[0].text).collect::<Vec<_>>()
    );
    assert_eq!(matches[0].spans[0].text, "سلام دنیا");
}

#[test]
fn rtl_tabular_gap_splits_runs_at_distinct_columns() {
    let presets = darky_render::presets();
    let config = Config::defaults(&presets);
    let theme = resolve_theme(&presets, &config.theme, "dark", None).expect("theme");
    let mut term = Terminal::new(20, 3, 100);
    term.feed("سلام          دنیا".as_bytes());
    let title = "darky";
    let tabs = [TabInfo { title, cwd: "/" }];
    let panes = [PaneView {
        tab_id: 0,
        group: 0,
        cwd: "/",
        term: &term,
        rect: Rect::new(0.0, 74.0, 800.0, 400.0),
        selection: None,
        focused: true,
    }];
    let mut ui = UiState::default();
    let scene = build_scene(
        800.0,
        500.0,
        Lang::Fa,
        &config,
        &presets,
        theme,
        &mut ui,
        &tabs,
        0,
        &panes,
        empty_overlays(),
    );
    let matches: Vec<&TextItem> = scene
        .texts
        .iter()
        .filter(|item| {
            item.spans
                .iter()
                .any(|span| span.text.contains("سلام") || span.text.contains("دنیا"))
        })
        .collect();
    assert_eq!(
        matches.len(),
        2,
        "wide Persian tabular gap must split into two runs: {:?}",
        matches.iter().map(|i| &i.spans[0].text).collect::<Vec<_>>()
    );
    let first = matches
        .iter()
        .find(|item| item.spans[0].text == "سلام")
        .expect("first RTL run");
    let second = matches
        .iter()
        .find(|item| item.spans[0].text == "دنیا")
        .expect("second RTL run");
    assert!(
        second.x > first.x + 4.0,
        "separate Persian runs must keep their column positions: first x {}, second x {}",
        first.x,
        second.x
    );
}

#[test]
fn rtl_different_foreground_colors_split_runs() {
    let presets = darky_render::presets();
    let config = Config::defaults(&presets);
    let theme = resolve_theme(&presets, &config.theme, "dark", None).expect("theme");
    let mut term = Terminal::new(20, 3, 100);
    term.feed("سلام ".as_bytes());
    term.feed(b"\x1b[31m");
    term.feed("دنیا".as_bytes());
    let title = "darky";
    let tabs = [TabInfo { title, cwd: "/" }];
    let panes = [PaneView {
        tab_id: 0,
        group: 0,
        cwd: "/",
        term: &term,
        rect: Rect::new(0.0, 74.0, 800.0, 400.0),
        selection: None,
        focused: true,
    }];
    let mut ui = UiState::default();
    let scene = build_scene(
        800.0,
        500.0,
        Lang::Fa,
        &config,
        &presets,
        theme,
        &mut ui,
        &tabs,
        0,
        &panes,
        empty_overlays(),
    );
    let matches: Vec<&TextItem> = scene
        .texts
        .iter()
        .filter(|item| {
            item.spans
                .iter()
                .any(|span| span.text.contains("سلام") || span.text.contains("دنیا"))
        })
        .collect();
    assert_eq!(
        matches.len(),
        2,
        "differently colored Persian words must split runs: {:?}",
        matches.iter().map(|i| &i.spans[0].text).collect::<Vec<_>>()
    );
    let first = matches
        .iter()
        .find(|item| item.spans[0].text == "سلام")
        .expect("default-colored RTL run");
    let second = matches
        .iter()
        .find(|item| item.spans[0].text == "دنیا")
        .expect("red RTL run");
    assert_ne!(
        first.spans[0].color, second.spans[0].color,
        "different foreground colors must be preserved"
    );
}

#[test]
fn settings_overlay_search_bar_does_not_overlap_settings_text() {
    let presets = darky_render::presets();
    let config = Config::defaults(&presets);
    let theme = resolve_theme(&presets, &config.theme, "dark", None).expect("theme");
    let title = "darky";
    let tabs = [TabInfo { title, cwd: "/" }];
    let mut ui = UiState {
        settings_open: true,
        settings_tab: SettingsTab::Appearance,
        ..Default::default()
    };
    let baseline = build_scene(
        500.0,
        500.0,
        Lang::En,
        &config,
        &presets,
        theme,
        &mut ui,
        &tabs,
        0,
        &[],
        empty_overlays(),
    );
    let overlays = FrameOverlays {
        search: Some(SearchOverlay {
            query: "find".to_string(),
            case_sensitive: false,
            regex: false,
            count: 0,
            current: 0,
        }),
        palette: None,
        paste_confirm: false,
        search_matches: &[],
        search_current: None,
        split_handles: &[],
    };
    let scene = build_scene(
        500.0,
        500.0,
        Lang::En,
        &config,
        &presets,
        theme,
        &mut ui,
        &tabs,
        0,
        &[],
        overlays,
    );
    let bar = ui
        .hits
        .iter()
        .find(|hit| matches!(hit.action, HitAction::SearchBar))
        .map(|hit| hit.rect)
        .expect("search bar hit target");
    assert!(has_text(&scene.ui_texts, "find"));
    for item in &baseline.ui_texts {
        let text: String = item.spans.iter().map(|span| span.text.as_str()).collect();
        let width = text.chars().count() as f32 * item.font_size * 0.55;
        let rect = Rect::new(item.x, item.y, width, item.line_height);
        assert!(
            !rect.intersects(&bar),
            "settings text {text:?} at {rect:?} overlaps search bar {bar:?}"
        );
    }
}

#[test]
fn command_palette_suppresses_topbar_hover_and_stays_topmost() {
    let presets = darky_render::presets();
    let config = Config::defaults(&presets);
    let theme = resolve_theme(&presets, &config.theme, "dark", None).expect("theme");
    let title = "darky";
    let tabs = [TabInfo { title, cwd: "/" }];
    let mut ui = UiState::default();
    let _ = build_scene(
        800.0,
        600.0,
        Lang::En,
        &config,
        &presets,
        theme,
        &mut ui,
        &tabs,
        0,
        &[],
        empty_overlays(),
    );
    let target = ui
        .hits
        .iter()
        .find(|hit| matches!(hit.action, HitAction::SettingsToggle))
        .map(|hit| hit.rect)
        .expect("settings button");
    ui.hover = Some((target.center_x(), target.center_y()));
    let overlays = FrameOverlays {
        search: None,
        palette: Some(PaletteOverlay {
            query: "palette-query".to_string(),
            items: vec!["palette-command".to_string()],
            selected: 0,
        }),
        paste_confirm: false,
        search_matches: &[],
        search_current: None,
        split_handles: &[],
    };
    let scene = build_scene(
        800.0,
        600.0,
        Lang::En,
        &config,
        &presets,
        theme,
        &mut ui,
        &tabs,
        0,
        &[],
        overlays,
    );
    let settings_tooltip = messages(Lang::En).settings;
    assert!(
        ui.tooltip_rect.is_none(),
        "background hover must not register a tooltip while palette is open"
    );
    assert!(!has_text(&scene.overlay_texts, settings_tooltip));
    assert!(!has_text(&scene.top_overlay_texts, settings_tooltip));
    assert!(scene.top_overlay_texts.is_empty());
    assert!(scene.top_overlays.is_empty());
    assert!(has_text(&scene.overlay_texts, "palette-query"));
    assert!(has_text(&scene.overlay_texts, "palette-command"));
    let last: String = scene
        .overlay_texts
        .last()
        .expect("palette text")
        .spans
        .iter()
        .map(|span| span.text.as_str())
        .collect();
    assert!(
        last.contains("palette-command"),
        "palette must be the top-most overlay text, got {last:?}"
    );
}

#[test]
fn persian_ctrl_alt_control_bytes_and_escape_close_settings() {
    use winit::event::ElementState;
    use winit::event::KeyEvent;
    use winit::keyboard::{Key, KeyCode, KeyLocation, ModifiersState, PhysicalKey};

    let ev = |code: KeyCode, ch: &str| KeyEvent {
        physical_key: PhysicalKey::Code(code),
        logical_key: Key::Character(ch.into()),
        text: Some(ch.into()),
        location: KeyLocation::Standard,
        state: ElementState::Pressed,
        repeat: false,
        text_with_all_modifiers: None,
        key_without_modifiers: Key::Character(ch.into()),
    };
    let ctrl = ModifiersState::CONTROL;
    let alt = ModifiersState::ALT;
    let cases: [(KeyCode, &str, ModifiersState, &[u8]); 4] = [
        (KeyCode::KeyC, "ز", ctrl, b"\x03"),
        (KeyCode::KeyD, "ی", ctrl, b"\x04"),
        (KeyCode::KeyZ, "ظ", ctrl, b"\x1a"),
        (KeyCode::KeyB, "ب", alt, b"\x1bb"),
    ];
    let term = Terminal::new(20, 4, 10);
    for (code, ch, mods, expected) in cases {
        let input = build_key_input(&ev(code, ch), mods, false);
        assert_eq!(term.encode_key(&input), expected, "{code:?} {ch}");
    }

    let mut ui = UiState {
        settings_open: true,
        ..Default::default()
    };
    assert!(ui.escape());
    assert!(!ui.settings_open);
    assert!(!ui.escape());
    // A dropdown must consume Escape before the settings panel.
    let mut dropdown = UiState {
        settings_open: true,
        starship_menu_open: true,
        ..Default::default()
    };
    assert!(dropdown.escape());
    assert!(!dropdown.starship_menu_open);
    assert!(dropdown.settings_open);
    assert!(dropdown.escape());
    assert!(!dropdown.settings_open);
}
