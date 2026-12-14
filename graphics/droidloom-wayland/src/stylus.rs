//! Forward complete tablet-tool state through Droidloom's native input path.
//!
//! Linux's tablet-v2 protocol exposes tip contact, hover, pressure, distance,
//! tilt, rotation and stylus buttons. Android's MotionEvent separates the same
//! information into contact, hover and button actions; the receiver converts
//! raw tilt axes into Android's tilt and orientation angles in the same way
//! Android's TouchInputMapper does.

use std::sync::Mutex;

use wayland_client::backend::ObjectId;
use wayland_client::protocol::{wl_seat::WlSeat, wl_surface::WlSurface};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum};
use wayland_protocols::wp::tablet::zv2::client::{
    zwp_tablet_manager_v2::ZwpTabletManagerV2,
    zwp_tablet_pad_v2::{self, ZwpTabletPadV2},
    zwp_tablet_seat_v2::{self, ZwpTabletSeatV2},
    zwp_tablet_tool_v2::{self, ButtonState, ZwpTabletToolV2},
    zwp_tablet_v2::{self, ZwpTabletV2},
};

use droidloom_input_protocol::{
    STYLUS_TOOL_ERASER as TOOL_ERASER, STYLUS_TOOL_STYLUS as TOOL_STYLUS,
};

use crate::{App, Contact, InputEvent, StylusAction, monotonic_timestamp_nanos};

// wl_touch uses nonnegative i32 identifiers. The mouse uses u32::MAX.
pub(super) const PEN_CONTACT_ID: u32 = u32::MAX - 1;
/// Android `AMOTION_EVENT_BUTTON_STYLUS_PRIMARY`.
const BUTTON_STYLUS_PRIMARY: u8 = 1 << 5;
/// Android `AMOTION_EVENT_BUTTON_STYLUS_SECONDARY`.
const BUTTON_STYLUS_SECONDARY: u8 = 1 << 6;
/// Linux evdev `BTN_STYLUS`.
const BTN_STYLUS: u32 = 0x14b;
/// Linux evdev `BTN_STYLUS2`.
const BTN_STYLUS2: u32 = 0x14c;

pub(super) struct Stylus {
    manager: Option<ZwpTabletManagerV2>,
    seats: Vec<(WlSeat, ZwpTabletSeatV2)>,
    pub(super) active: Option<(ObjectId, Contact)>,
    pub(super) hover: Option<Contact>,
}

impl Stylus {
    pub(super) fn new(manager: Option<ZwpTabletManagerV2>) -> Self {
        Self {
            manager,
            seats: Vec::new(),
            active: None,
            hover: None,
        }
    }

    pub(super) fn add_seat(&mut self, seat: WlSeat, qh: &QueueHandle<App>) {
        if let Some(manager) = &self.manager
            && !self.seats.iter().any(|(bound, _)| *bound == seat)
        {
            let tablet_seat = manager.get_tablet_seat(&seat, qh, ());
            self.seats.push((seat, tablet_seat));
        }
    }

    pub(super) fn remove_seat(&mut self, seat: &WlSeat) -> bool {
        let Some(index) = self.seats.iter().position(|(bound, _)| bound == seat) else {
            return false;
        };
        self.seats.swap_remove(index).1.destroy();
        true
    }
}

#[derive(Default)]
struct Tool {
    /// Android ToolType of the active tool.
    tool: u8,
    pen: bool,
    surface: Option<WlSurface>,
    position: Option<(f64, f64)>,
    pressure: u16,
    distance: u16,
    tilt_x: i16,
    tilt_y: i16,
    rotation: i16,
    buttons: u8,
    releases: u8,
    presses: u8,
    down: Option<u32>,
    up: bool,
    left: bool,
    changed: bool,
    hover_sent: bool,
}

fn centidegrees(degrees: f64) -> i16 {
    (degrees * 100.0)
        .round()
        .clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16
}

fn bits(mut mask: u8) -> impl Iterator<Item = u8> {
    std::iter::from_fn(move || {
        if mask == 0 {
            return None;
        }
        let bit = 1_u8 << mask.trailing_zeros();
        mask &= !bit;
        Some(bit)
    })
}

impl Tool {
    fn action_for(&self, action: StylusAction) -> u8 {
        action as u8
    }

    fn event(
        &self,
        contact: Contact,
        action: StylusAction,
        buttons: u8,
        action_button: u8,
    ) -> InputEvent {
        InputEvent::Stylus {
            action,
            pointer_id: contact.pointer_id,
            x_fixed: contact.position_fixed.0,
            y_fixed: contact.position_fixed.1,
            pressure: self.pressure,
            distance: self.distance,
            tilt_x: self.tilt_x,
            tilt_y: self.tilt_y,
            rotation: self.rotation,
            tool: self.tool,
            buttons,
            action_button,
        }
    }

    fn send(
        &self,
        app: &mut App,
        contact: Contact,
        action: StylusAction,
        buttons: u8,
        action_button: u8,
        time: u32,
    ) -> bool {
        let _ = self.action_for(action);
        let result = monotonic_timestamp_nanos()
            .map(|now| app.motion_times.event(time, None, now))
            .and_then(|timestamp| {
                app.send_input(
                    contact.object,
                    self.event(contact, action, buttons, action_button),
                    timestamp,
                )
            });
        match result {
            Ok(sent) => sent,
            Err(error) => {
                app.fail(&error);
                false
            }
        }
    }

    fn hover_contact(&self, app: &App, object: crate::TaskObjectId) -> Option<Contact> {
        let position = self.position?;
        Some(Contact {
            object,
            pointer_id: PEN_CONTACT_ID,
            position_fixed: app.fixed_position(object, position),
        })
    }

    fn active_or_hover(&self, app: &App, object: crate::TaskObjectId) -> Option<Contact> {
        app.stylus
            .active
            .as_ref()
            .map(|(_, contact)| *contact)
            .or_else(|| app.stylus.hover)
            .or_else(|| self.hover_contact(app, object))
    }

    fn update_contact_position(&self, app: &App, mut contact: Contact) -> Contact {
        if let Some(position) = self.position {
            contact.position_fixed = app.fixed_position(contact.object, position);
        }
        contact
    }

    fn frame(&mut self, app: &mut App, tool: ObjectId, time: u32) {
        let down = self.down.take();
        let up = std::mem::take(&mut self.up);
        let left = std::mem::take(&mut self.left);
        let changed = std::mem::take(&mut self.changed);
        let releases = std::mem::take(&mut self.releases);
        let presses = std::mem::take(&mut self.presses);
        if !self.pen {
            return;
        }
        let Some(object) = self
            .surface
            .as_ref()
            .and_then(|surface| app.task_for_surface(surface))
        else {
            if left {
                self.reset(app);
            }
            return;
        };

        // Android dispatches button releases before pointer/hover transitions.
        if releases != 0
            && let Some(contact) = self.active_or_hover(app, object)
        {
            let mut state = (self.buttons & !presses) | releases;
            for bit in bits(releases) {
                state &= !bit;
                self.send(
                    app,
                    contact,
                    StylusAction::ButtonRelease,
                    state,
                    bit,
                    time,
                );
            }
        }

        if left {
            if let Some((owner, contact)) = app.stylus.active.as_ref().cloned()
                && owner == tool
            {
                let contact = self.update_contact_position(app, contact);
                self.send(app, contact, StylusAction::Up, self.buttons, 0, time);
                app.stylus.active = None;
            }
            if self.hover_sent
                && let Some(contact) = app.stylus.hover
            {
                self.send(app, contact, StylusAction::HoverExit, self.buttons, 0, time);
            }
            self.reset(app);
            return;
        }

        if let Some(serial) = down
            && app.stylus.active.is_none()
            && let Some(contact) = self.hover_contact(app, object)
        {
            app.clipboard.serial(serial);
            app.text_input.note_touch();
            if self.hover_sent {
                if let Some(hover) = app.stylus.hover {
                    self.send(
                        app,
                        hover,
                        StylusAction::HoverExit,
                        self.buttons,
                        0,
                        time,
                    );
                }
                self.hover_sent = false;
                app.stylus.hover = None;
            }
            if self.send(app, contact, StylusAction::Down, self.buttons, 0, time) {
                app.stylus.active = Some((tool.clone(), contact));
            }
        }

        if let Some((owner, mut contact)) = app.stylus.active.as_ref().cloned()
            && owner == tool
        {
            contact = self.update_contact_position(app, contact);
            if up {
                self.send(app, contact, StylusAction::Up, self.buttons, 0, time);
                app.stylus.active = None;
            } else if changed {
                self.send(app, contact, StylusAction::Motion, self.buttons, 0, time);
                app.stylus.active = Some((owner, contact));
            }
        }

        // Hover resumes whenever the tool remains in proximity without contact,
        // including directly after a tip Up frame.
        if app.stylus.active.is_none()
            && let Some(contact) = self.hover_contact(app, object)
        {
            app.stylus.hover = Some(contact);
            if !self.hover_sent {
                self.send(
                    app,
                    contact,
                    StylusAction::HoverEnter,
                    self.buttons,
                    0,
                    time,
                );
                self.hover_sent = true;
                self.send(
                    app,
                    contact,
                    StylusAction::HoverMove,
                    self.buttons,
                    0,
                    time,
                );
            } else if changed || up {
                self.send(
                    app,
                    contact,
                    StylusAction::HoverMove,
                    self.buttons,
                    0,
                    time,
                );
            }
        }

        // Android dispatches button presses after pointer and hover updates.
        if presses != 0
            && let Some(contact) = self.active_or_hover(app, object)
        {
            let mut state = self.buttons & !presses;
            for bit in bits(presses) {
                state |= bit;
                self.send(
                    app,
                    contact,
                    StylusAction::ButtonPress,
                    state,
                    bit,
                    time,
                );
            }
        }
    }

    fn reset(&mut self, app: &mut App) {
        app.stylus.hover = None;
        self.surface = None;
        self.position = None;
        self.pressure = 0;
        self.distance = 0;
        self.tilt_x = 0;
        self.tilt_y = 0;
        self.rotation = 0;
        self.buttons = 0;
        self.releases = 0;
        self.presses = 0;
        self.hover_sent = false;
    }
}

impl Dispatch<ZwpTabletSeatV2, ()> for App {
    fn event(
        _: &mut Self,
        _: &ZwpTabletSeatV2,
        _: zwp_tablet_seat_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }

    wayland_client::event_created_child!(App, ZwpTabletSeatV2, [
        zwp_tablet_seat_v2::EVT_TABLET_ADDED_OPCODE => (ZwpTabletV2, ()),
        zwp_tablet_seat_v2::EVT_TOOL_ADDED_OPCODE => (ZwpTabletToolV2, Mutex::new(Tool::default())),
        zwp_tablet_seat_v2::EVT_PAD_ADDED_OPCODE => (ZwpTabletPadV2, ())
    ]);
}

impl Dispatch<ZwpTabletToolV2, Mutex<Tool>> for App {
    fn event(
        app: &mut Self,
        proxy: &ZwpTabletToolV2,
        event: zwp_tablet_tool_v2::Event,
        state: &Mutex<Tool>,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwp_tablet_tool_v2::{Event, Type};
        let mut tool = state.lock().expect("tablet tool state");
        match event {
            Event::Type { tool_type } => match tool_type {
                WEnum::Value(Type::Eraser) => {
                    tool.pen = true;
                    tool.tool = TOOL_ERASER;
                }
                WEnum::Value(
                    Type::Pen | Type::Brush | Type::Pencil | Type::Airbrush,
                ) => {
                    tool.pen = true;
                    tool.tool = TOOL_STYLUS;
                }
                _ => {
                    tool.pen = false;
                    tool.tool = 0;
                }
            },
            Event::ProximityIn { surface, .. } => {
                tool.surface = Some(surface);
                tool.position = None;
                tool.pressure = 0;
                tool.distance = 0;
                tool.tilt_x = 0;
                tool.tilt_y = 0;
                tool.rotation = 0;
                tool.buttons = 0;
                tool.releases = 0;
                tool.presses = 0;
                tool.hover_sent = false;
                tool.changed = false;
            }
            Event::ProximityOut => tool.left = true,
            Event::Down { serial } => tool.down = Some(serial),
            Event::Up => tool.up = true,
            Event::Motion { x, y } => {
                tool.position = Some((x, y));
                tool.changed = true;
            }
            Event::Pressure { pressure } => {
                tool.pressure = u16::try_from(pressure).unwrap_or(u16::MAX);
                tool.changed = true;
            }
            Event::Distance { distance } => {
                tool.distance = u16::try_from(distance).unwrap_or(u16::MAX);
                tool.changed = true;
            }
            Event::Tilt { tilt_x, tilt_y } => {
                tool.tilt_x = centidegrees(tilt_x);
                tool.tilt_y = centidegrees(tilt_y);
                tool.changed = true;
            }
            Event::Rotation { degrees } => {
                tool.rotation = centidegrees(degrees);
                tool.changed = true;
            }
            Event::Button { button, state, .. } => {
                let bit = match button {
                    BTN_STYLUS => Some(BUTTON_STYLUS_PRIMARY),
                    BTN_STYLUS2 => Some(BUTTON_STYLUS_SECONDARY),
                    _ => None,
                };
                if let Some(bit) = bit {
                    match state {
                        WEnum::Value(ButtonState::Pressed) => {
                            if tool.buttons & bit == 0 {
                                tool.buttons |= bit;
                                tool.presses |= bit;
                            }
                        }
                        WEnum::Value(ButtonState::Released) => {
                            if tool.buttons & bit != 0 {
                                tool.buttons &= !bit;
                                tool.releases |= bit;
                            }
                        }
                        _ => {}
                    }
                }
            }
            Event::Frame { time } => tool.frame(app, proxy.id(), time),
            Event::Removed => {
                if let Some((owner, contact)) = app.stylus.active.clone()
                    && owner == proxy.id()
                {
                    app.retire_contacts(Some(contact.object));
                }
                if app.stylus.hover.is_some() {
                    app.stylus.hover = None;
                }
                proxy.destroy();
            }
            _ => {}
        }
    }
}

impl Dispatch<ZwpTabletV2, ()> for App {
    fn event(
        _: &mut Self,
        tablet: &ZwpTabletV2,
        event: zwp_tablet_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(event, zwp_tablet_v2::Event::Removed) {
            tablet.destroy();
        }
    }
}

// Pads are separate from the tip. Their child objects still need Wayland
// dispatch when a compositor advertises a graphics tablet with pad controls.
mod pad {
    use super::*;
    use wayland_protocols::wp::tablet::zv2::client::{
        zwp_tablet_pad_group_v2::{self, ZwpTabletPadGroupV2},
        zwp_tablet_pad_ring_v2::ZwpTabletPadRingV2,
        zwp_tablet_pad_strip_v2::ZwpTabletPadStripV2,
    };

    impl Dispatch<ZwpTabletPadV2, ()> for App {
        fn event(
            _: &mut Self,
            pad: &ZwpTabletPadV2,
            event: zwp_tablet_pad_v2::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            if matches!(event, zwp_tablet_pad_v2::Event::Removed) {
                pad.destroy();
            }
        }
        wayland_client::event_created_child!(App, ZwpTabletPadV2, [
            zwp_tablet_pad_v2::EVT_GROUP_OPCODE => (ZwpTabletPadGroupV2, ())
        ]);
    }

    impl Dispatch<ZwpTabletPadGroupV2, ()> for App {
        fn event(
            _: &mut Self,
            _: &ZwpTabletPadGroupV2,
            _: zwp_tablet_pad_group_v2::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
        wayland_client::event_created_child!(App, ZwpTabletPadGroupV2, [
            zwp_tablet_pad_group_v2::EVT_RING_OPCODE => (ZwpTabletPadRingV2, ()),
            zwp_tablet_pad_group_v2::EVT_STRIP_OPCODE => (ZwpTabletPadStripV2, ())
        ]);
    }

    wayland_client::delegate_noop!(App: ignore ZwpTabletPadRingV2);
    wayland_client::delegate_noop!(App: ignore ZwpTabletPadStripV2);
}

wayland_client::delegate_noop!(App: ignore ZwpTabletManagerV2);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tilt_centidegrees_clamp_to_wire_range() {
        assert_eq!(centidegrees(45.0), 4500);
        assert_eq!(centidegrees(-12.345), -1235);
        assert_eq!(centidegrees(1000.0), i16::MAX);
    }

    #[test]
    fn stylus_events_keep_every_axis_and_button_bit() {
        let tool = Tool {
            tool: TOOL_STYLUS,
            pressure: 1024,
            distance: 32768,
            tilt_x: -4500,
            tilt_y: 2350,
            rotation: 120,
            buttons: BUTTON_STYLUS_PRIMARY | BUTTON_STYLUS_SECONDARY,
            ..Tool::default()
        };
        let contact = Contact {
            object: crate::TaskObjectId(42),
            pointer_id: PEN_CONTACT_ID,
            position_fixed: (7 << 16, 13 << 16),
        };
        assert_eq!(
            tool.event(
                contact,
                StylusAction::ButtonPress,
                BUTTON_STYLUS_PRIMARY | BUTTON_STYLUS_SECONDARY,
                BUTTON_STYLUS_SECONDARY,
            ),
            InputEvent::Stylus {
                action: StylusAction::ButtonPress,
                pointer_id: PEN_CONTACT_ID,
                x_fixed: 7 << 16,
                y_fixed: 13 << 16,
                pressure: 1024,
                distance: 32768,
                tilt_x: -4500,
                tilt_y: 2350,
                rotation: 120,
                tool: TOOL_STYLUS,
                buttons: BUTTON_STYLUS_PRIMARY | BUTTON_STYLUS_SECONDARY,
                action_button: BUTTON_STYLUS_SECONDARY,
            }
        );
    }
}
