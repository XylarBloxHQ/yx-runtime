use std::collections::HashMap;
use std::ops::Deref;
use std::sync::Arc;

use objc::Id;

pub mod app;
pub mod base;
pub mod control;
pub mod desk;
pub mod dialog;
pub mod door;
pub mod event;
mod keys;
pub mod layer;
pub mod layout;
pub mod link;
pub mod look;
pub mod menu;
pub mod nib;
pub mod run;
pub mod screen;
pub mod styled;
pub mod text;
pub mod ui;
pub mod view;
pub mod window;
pub mod wl;

use super::objc;

pub struct Surface {
    pub display: usize,
    pub surface: usize,
    area: Arc<ui::Area>,
}

impl Deref for Surface {
    type Target = ui::Area;

    fn deref(&self) -> &ui::Area {
        &self.area
    }
}

pub fn surface(view_or_layer: Id) -> Option<Surface> {
    let spots = *view::SPOTS
        .lock()
        .unwrap()
        .iter()
        .find(|s| s.view == view_or_layer || s.layer == view_or_layer && s.layer != 0)?;
    if !spots.shown || spots.at.w < 1.0 || spots.at.h < 1.0 {
        return None;
    }
    {
        let mut card = view::CARD.lock().unwrap();
        if !card.contains(&spots.view) {
            card.push(spots.view);
        }
    }
    let area = ui::with(|ui| {
        let w = ui.win(spots.win).filter(|w| w.ready)?;
        if w.parts.iter().any(|p| p.key == spots.view) {
            return w
                .parts
                .iter()
                .find(|p| p.key == spots.view)
                .map(|p| p.area.clone());
        }

        let whole = spots.at.x <= 0.5
            && spots.at.y <= 0.5
            && spots.at.x + spots.at.w + 0.5 >= w.w as f64
            && spots.at.y + spots.at.h + 0.5 >= w.h as f64;
        let free =
            !w.taken() || w.owner == spots.view || !view::CARD.lock().unwrap().contains(&w.owner);
        if whole && free {
            ui.take(spots.win, spots.view)
        } else {
            ui.part(spots.win, spots.view, view::points(spots.at), true)
        }
    })?;
    Some(Surface {
        display: ui::display()?,
        surface: area.surface,
        area,
    })
}

pub fn list(map: &mut HashMap<&'static str, usize>) {
    for f in [app::list, layer::list, look::list, screen::list, desk::list] {
        f(map);
    }
    objc::string_constants(
        map,
        "NSAppearanceNameAqua NSAppearanceNameDarkAqua NSAppearanceNameVibrantLight \
         NSAppearanceNameVibrantDark NSDeviceRGBColorSpace NSCalibratedRGBColorSpace \
         NSDeviceWhiteColorSpace NSCalibratedWhiteColorSpace NSDeviceSize NSDeviceResolution \
         NSDeviceIsScreen NSModalPanelRunLoopMode NSEventTrackingRunLoopMode \
         NSPasteboardTypeString=public.utf8-plain-text NSPasteboardTypePNG=public.png \
         NSPasteboardTypeTIFF=public.tiff NSPasteboardTypeURL=public.url \
         NSPasteboardTypeFileURL=public.file-url NSPasteboardTypeHTML=public.html \
         NSStringPboardType NSFontAttributeName=NSFont NSForegroundColorAttributeName=NSColor \
         NSBackgroundColorAttributeName=NSBackgroundColor \
         NSParagraphStyleAttributeName=NSParagraphStyle NSUnderlineStyleAttributeName=NSUnderline \
         NSLinkAttributeName=NSLink NSApplicationDidChangeScreenParametersNotification \
         NSApplicationDidFinishLaunchingNotification NSApplicationWillFinishLaunchingNotification \
         NSApplicationWillTerminateNotification NSApplicationDidBecomeActiveNotification \
         NSApplicationDidResignActiveNotification NSApplicationWillBecomeActiveNotification \
         NSApplicationWillResignActiveNotification NSApplicationDidHideNotification \
         NSApplicationDidUnhideNotification NSApplicationDidChangeOcclusionStateNotification \
         NSWindowDidBecomeKeyNotification NSWindowDidResignKeyNotification \
         NSWindowDidBecomeMainNotification NSWindowDidResignMainNotification \
         NSWindowDidChangeBackingPropertiesNotification NSWindowDidChangeScreenNotification \
         NSWindowDidChangeOcclusionStateNotification NSWindowWillMiniaturizeNotification \
         NSWindowDidMiniaturizeNotification NSWindowDidDeminiaturizeNotification \
         NSWindowDidResizeNotification NSWindowDidMoveNotification NSWindowWillCloseNotification \
         NSWindowWillEnterFullScreenNotification NSWindowDidEnterFullScreenNotification \
         NSWindowWillExitFullScreenNotification NSWindowDidExitFullScreenNotification \
         NSWindowWillStartLiveResizeNotification NSWindowDidEndLiveResizeNotification \
         NSViewFrameDidChangeNotification NSViewBoundsDidChangeNotification \
         NSTextDidChangeNotification NSTextDidEndEditingNotification \
         NSTextDidBeginEditingNotification NSControlTextDidChangeNotification \
         NSControlTextDidEndEditingNotification NSTextViewDidChangeSelectionNotification \
         NSWorkspaceDidWakeNotification NSWorkspaceWillSleepNotification \
         NSWorkspaceDidActivateApplicationNotification \
         NSWorkspaceDidLaunchApplicationNotification \
         NSWorkspaceDidTerminateApplicationNotification NSWorkspaceLaunchConfigurationArguments \
         NSWorkspaceLaunchConfigurationEnvironment NSWorkspaceLaunchConfigurationArchitecture \
         NSWorkspaceLaunchConfigurationAppleEvent NSWorkspaceApplicationKey",
    );

    map.insert(
        "NSAppKitVersionNumber",
        objc::cell(2487.0f64.to_bits() as usize),
    );
    map.insert(
        "NSViewNoIntrinsicMetric",
        objc::cell((-1.0f64).to_bits() as usize),
    );
    map.insert(
        "NSViewNoInstrinsicMetric",
        objc::cell((-1.0f64).to_bits() as usize),
    );
}

pub fn register() {
    for f in [
        nib::register,
        view::register,
        layer::setup,
        layout::setup,
        window::setup,
        app::setup,
        event::register,
        screen::register,
        link::register,
        look::setup,
        styled::setup,
        text::setup,
        desk::setup,
        control::setup,
        dialog::setup,
        menu::setup,
    ] {
        f();
    }
}
