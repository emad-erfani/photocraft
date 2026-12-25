//! The macOS menu bar: the same menus as the in-window bar ([`crate::menus::items::model`]), laid
//! out the way a Mac app's are by craft-menu's [`mac_layout`] and handed to craft-menu's platform
//! backend.
//!
//! craft-menu owns the layout, the clash rules, the key equivalents and the driver. This module
//! supplies what is PhotoCraft's: the app name, the translated labels, the shortcuts bound outside
//! the menus and the gate and modal rules ([`crate::menus::menu_gate`]). The menus are laid out again
//! only when the model's bar or the keymap changed.
//!
//! A menu click is a fired command ([`poll`] fires it with `FireSource::Menu`); the runtime's
//! drain runs it like any other fired command, so the menu has no command path of its own.

use craft::menu::{Layout, LayoutOptions, NativeMenu};
use craft::ui::runtime::commands::{FireSource, fire, holder};
use craft::ui::runtime::windows::WindowHost;

use photocraft_engine::prefs::MenuLocation;

use crate::PhotocraftApp;
use crate::i18n::{Lang, language_scope, tr};
use crate::menus::items;

/// The name the app menu, About, Hide and Quit show.
pub const APP_NAME: &str = "PhotoCraft";

/// The Mac menu layout in the saved interface language.
#[cfg(any(target_os = "macos", target_os = "linux", test))]
pub(crate) fn laid_out(app: &mut PhotocraftApp, ctx: &egui::Context) -> Layout {
    let lang = Lang::from_pref(&app.session.prefs().interface.language);
    let _language = language_scope(lang);
    layout(items::model(app, ctx), ctx, lang)
}

fn layout(model: &items::MenuModel, ctx: &egui::Context, lang: Lang) -> Layout {
    let label = |english: &'static str| tr(lang, english).to_string();
    // The system items give way to the command the keymap gives a key to, in a menu or not (tool keys, canvas keys).
    let keys = |chord: &craft::keymap::Chord| holder(ctx, chord);
    let options = LayoutOptions::new(APP_NAME).label(&label).keys(&keys);
    // Tests exercise the Mac layout on every platform.
    #[cfg(all(target_os = "linux", not(test)))]
    return craft::menu::desktop_layout(model.source(), craft::menu::Target::Linux, &options);
    #[cfg(any(not(target_os = "linux"), test))]
    craft::menu::mac_layout(model.source(), &options)
}

/// Whether menus stay inside the window instead of the platform menu (macOS menu bar or Linux global menu).
pub fn menus_in_window(app: &PhotocraftApp) -> bool {
    if app.services.force_in_window_menus {
        return true;
    }
    #[cfg(target_os = "linux")]
    {
        app.session.prefs().interface.menu_location == MenuLocation::InWindow
    }
    #[cfg(not(target_os = "linux"))]
    false
}

/// Whether the app should try to install a menu outside the window this run.
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub fn wants_out_of_window_menu(app: &PhotocraftApp) -> bool {
    !menus_in_window(app)
}

/// Installs the macOS menu bar or the Linux global menu; `None` where there is none.
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub fn install(ctx: &egui::Context, app: &mut PhotocraftApp) -> Option<NativeMenu> {
    if menus_in_window(app) {
        return None;
    }
    let layout = laid_out(app, ctx);
    craft::menu::mac::install_with(ctx, &layout.bar, craft::menu::mac::MacOptions::default().window_list(false))
}

/// `None`: this platform has no menu bar outside the window.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn install(_ctx: &egui::Context, _app: &mut PhotocraftApp) -> Option<NativeMenu> {
    None
}

/// Before the frame: reads the menu's events and fires the clicks the gate allows into the runtime.
/// Key equivalents reach egui as key presses inside craft-menu's driver.
pub fn poll(app: &mut PhotocraftApp, ctx: &egui::Context) {
    let Some(native) = app.services.native_menu.as_mut() else { return };
    native.poll(ctx);
    let clicks = native.take_clicks(ctx);
    for command in clicks {
        if crate::dialogs::full_screen_notice::native_selection(app, &command) {
            continue;
        }
        fire(ctx, command, FireSource::Menu);
    }
}

/// Once per frame after the pass: sets what may run from the menus and brings the menus up to date
/// when what they show changed: the model's bar (its revision) or the keymap whose keys the layout
/// gives way to.
pub fn sync(app: &mut PhotocraftApp, ctx: &egui::Context) {
    // Taken out for the pass: the layout borrows the whole app.
    let Some(mut native) = app.services.native_menu.take() else { return };
    let (gate, rules) = crate::menus::menu_gate(app);
    native.set_gate(gate.text_editing(WindowHost::of(ctx).typing()));
    native.set_modal_rules(rules);
    // The revision and layout must both use the saved language, even before drawing catches up.
    let lang = Lang::from_pref(&app.session.prefs().interface.language);
    let _language = language_scope(lang);
    let keymap = app.framework.keymap_inputs();
    let model = items::model(app, ctx);
    let shown = (model.bar.revision(), keymap);
    for c in native.sync_with(&shown, || layout(model, ctx, lang)) {
        log::info!("menu: {} is {} on macOS and {} in PhotoCraft; {}", c.shortcut.portable(), c.system, c.command.id, c.resolution);
    }
    app.services.native_menu = Some(native);
}

/// What decides whether menus live outside the window; when this changes the installation is updated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlacementKey {
    pub force_in_window: bool,
    pub menu_location: MenuLocation,
}

/// Brings the out-of-window menu in line with the preferences and launch overrides.
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub fn sync_installation(app: &mut PhotocraftApp, ctx: &egui::Context) {
    let key = PlacementKey { force_in_window: app.services.force_in_window_menus, menu_location: app.session.prefs().interface.menu_location };
    let previous = app.prefs_rt.menu_sync_key.replace(key);
    if previous == Some(key) {
        return;
    }
    if !wants_out_of_window_menu(app) {
        app.services.native_menu = None;
    } else if previous.is_some() {
        // On the first pass startup has already installed the menu (or found no registrar): keep it.
        app.services.native_menu = install(ctx, app);
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn sync_installation(_app: &mut PhotocraftApp, _ctx: &egui::Context) {}

/// Whether the desktop shows menus outside the window right now.
pub fn has_out_of_window_menu(app: &PhotocraftApp) -> bool {
    app.services.native_menu.is_some()
}

#[cfg(test)]
mod tests;
