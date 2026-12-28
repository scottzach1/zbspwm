//! Hotkeys, the mouse, and which window has the keyboard.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use wayland_client::QueueHandle;
use zbspwm_core::{Config, Drag, NodeId, PointerAction};
use zbspwm_hotkeys::Key;

use super::River;
use crate::protocol::layer_shell::river_layer_shell_seat_v1::RiverLayerShellSeatV1;
use crate::protocol::window_management::river_pointer_binding_v1::RiverPointerBindingV1;
use crate::protocol::window_management::river_seat_v1::{Modifiers, RiverSeatV1};
use crate::protocol::window_management::river_window_v1::RiverWindowV1;
use crate::protocol::xkb_bindings::river_xkb_binding_v1::RiverXkbBindingV1;
use crate::protocol::xkb_bindings::river_xkb_bindings_seat_v1::RiverXkbBindingsSeatV1;
use crate::protocol::xkb_bindings::river_xkb_bindings_v1::RiverXkbBindingsV1;
use crate::spawn;

/// How long to wait for the next key of a chain, as in sxhkd.
const CHAIN_TIMEOUT: Duration = Duration::from_secs(3);

/// The left, middle and right button, as Linux numbers them.
const BUTTONS: [u32; 3] = [0x110, 0x112, 0x111];

/// How a held key repeats. The same as river's defaults for windows.
pub(super) const REPEAT_DELAY: Duration = Duration::from_millis(400);
pub(super) const REPEAT_INTERVAL: Duration = Duration::from_millis(25);

/// Whether a bar or menu has the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LayerFocus {
    None,
    /// Until zbspwm gives it to a window.
    Shared,
    Exclusive,
}

/// The mouse of a seat. River's events are only noted, and used in the manage
/// sequence that follows them.
#[derive(Default)]
pub(super) struct Pointer {
    /// In the order of `BUTTONS`, each with whether it is enabled.
    pub(super) buttons: Vec<(Binding, bool)>,
    /// The modifier that they are for.
    pub(super) modifiers: u32,
    pub(super) position: Option<(i32, i32)>,
    /// The window below it.
    pub(super) window: Option<RiverWindowV1>,
    /// Since the last sequence. An entered window has come to the pointer on its
    /// own if the pointer has not moved.
    pub(super) entered: bool,
    pub(super) moved: bool,
    /// The window that gets the focus if it is still below the pointer once it has
    /// arrived.
    pub(super) awaited: Option<NodeId>,
    pub(super) pressed: Option<usize>,
    /// What a held button does.
    pub(super) dragged: Option<Dragged>,
}

pub(super) struct Dragged {
    pub(super) node: NodeId,
    pub(super) action: PointerAction,
    pub(super) drag: Drag,
    /// How far the pointer has moved, and how much of that is done.
    pub(super) distance: (i32, i32),
    pub(super) done: (i32, i32),
    pub(super) released: bool,
}

/// What tells zbspwm about a hotkey.
pub(super) enum Binding {
    Key(RiverXkbBindingV1),
    Button(RiverPointerBindingV1),
}

impl Binding {
    /// Turns it on or off, unless it already is.
    fn switch(&self, enabled: &mut bool, want: bool) {
        match (self, want) {
            _ if *enabled == want => {}
            (Self::Key(binding), true) => binding.enable(),
            (Self::Key(binding), false) => binding.disable(),
            (Self::Button(binding), true) => binding.enable(),
            (Self::Button(binding), false) => binding.disable(),
        }
        *enabled = want;
    }

    fn destroy(&self) {
        match self {
            Self::Key(binding) => binding.destroy(),
            Self::Button(binding) => binding.destroy(),
        }
    }
}

pub(super) struct Seat {
    pub(super) proxy: RiverSeatV1,
    pub(super) layers: Option<RiverLayerShellSeatV1>,
    pub(super) layer_focus: LayerFocus,
    /// Neither a bar or menu nor the lock screen had the keyboard in the last sequence.
    pub(super) is_free: bool,
    /// What was last given the keyboard.
    pub(super) focused: Option<NodeId>,
    /// The user chose a window, which takes the keyboard back from a bar even if
    /// that window already had the focus.
    pub(super) chosen: bool,
    pub(super) keys: Option<RiverXkbBindingsSeatV1>,
    /// Each with whether it is enabled.
    pub(super) bindings: BTreeMap<Key, (Binding, bool)>,
    /// The next key goes to zbspwm, even if it is not a hotkey.
    pub(super) eats_next: bool,
    pub(super) pointer: Pointer,
    pub(super) removed: bool,
}

impl Seat {
    fn destroy(&self) {
        for (binding, _) in self.bindings.values() {
            binding.destroy();
        }
        for (button, _) in &self.pointer.buttons {
            button.destroy();
        }
        if let Some(keys) = &self.keys {
            keys.destroy();
        }
        if let Some(layers) = &self.layers {
            layers.destroy();
        }
        self.proxy.destroy();
    }

    /// Has exactly the wanted hotkeys enabled.
    fn bind_hotkeys(
        &mut self,
        wanted: &BTreeSet<Key>,
        bindings: &RiverXkbBindingsV1,
        queue: &QueueHandle<River>,
    ) {
        for &key in wanted {
            self.bindings.entry(key).or_insert_with(|| {
                let modifiers = Modifiers::from_bits_retain(key.modifiers);
                if let Some(button) = key.button() {
                    let binding = self
                        .proxy
                        .get_pointer_binding(button, modifiers, queue, key);
                    return (Binding::Button(binding), false);
                }
                let binding =
                    bindings.get_xkb_binding(&self.proxy, key.keysym, modifiers, queue, key);
                // As in sxhkd, a hotkey does not depend on the keyboard
                // layout that is active.
                binding.set_layout_override(0);
                (Binding::Key(binding), false)
            });
        }
        for (key, (binding, enabled)) in &mut self.bindings {
            let want = wanted.contains(key);
            binding.switch(enabled, want);
        }
    }

    /// Has the buttons enabled that do something with the modifier.
    fn bind_buttons(&mut self, config: &Config, locked: bool, queue: &QueueHandle<River>) {
        let (modifiers, actions) = (config.pointer_modifier as u32, config.pointer_actions);
        let pointer = &mut self.pointer;
        if pointer.modifiers != modifiers {
            for (button, _) in pointer.buttons.drain(..) {
                button.destroy();
            }
            let held = Modifiers::from_bits_retain(modifiers);
            pointer.modifiers = modifiers;
            pointer.buttons = (0..BUTTONS.len())
                .map(|at| {
                    let data = (self.proxy.clone(), at);
                    let binding = self
                        .proxy
                        .get_pointer_binding(BUTTONS[at], held, queue, data);
                    (Binding::Button(binding), false)
                })
                .collect();
        }
        let hotkeys = || self.bindings.iter().filter(|(_, (_, enabled))| *enabled);
        for (at, (button, enabled)) in pointer.buttons.iter_mut().enumerate() {
            // Only one of the two can have the button, and somebody asked for
            // the hotkey, while the action may be the default.
            let is_hotkey = hotkeys()
                .any(|(key, _)| key.modifiers == modifiers && key.button() == Some(BUTTONS[at]));
            // River leaves them active on the lock screen too.
            let want = !locked && actions[at] != PointerAction::None && !is_hotkey;
            button.switch(enabled, want);
        }
    }
}

impl River {
    pub(super) fn update_seats(&mut self) {
        let repeats = &mut self.repeats;
        self.seats.retain(|seat| {
            if seat.removed {
                seat.destroy();
                // Its keys never go up.
                repeats.take();
            }
            !seat.removed
        });
        let Some(bindings) = &self.bindings else {
            return;
        };
        // River leaves bindings active on the lock screen, so turn them off.
        let wanted = if self.locked {
            self.hotkeys.wanted_on_lock_screen()
        } else {
            self.hotkeys.wanted()
        };
        // A wrong key ends a chain, and should not reach the window.
        let eats_next = self.hotkeys.in_chain() && !self.hotkeys.is_locked();
        for seat in &mut self.seats {
            seat.bind_hotkeys(&wanted, bindings, &self.queue);
            let keys = seat
                .keys
                .get_or_insert_with(|| bindings.get_seat(&seat.proxy, &self.queue, ()));
            if eats_next {
                keys.ensure_next_key_eaten();
            } else if seat.eats_next {
                keys.cancel_ensure_next_key_eaten();
            }
            seat.eats_next = eats_next;
        }
    }

    pub(super) fn update_pointers(&mut self) {
        let actions = self.state.config().pointer_actions;
        for seat in &mut self.seats {
            seat.bind_buttons(self.state.config(), self.locked, &self.queue);
            let pointer = &mut seat.pointer;
            let entered = std::mem::take(&mut pointer.entered);
            let moved = std::mem::take(&mut pointer.moved);
            let awaited = pointer.awaited.take();
            let pressed = pointer.pressed.take();
            let at = pointer.position.unwrap_or_default();
            if let Some(dragged) = &mut pointer.dragged {
                let Dragged {
                    node,
                    action,
                    drag,
                    distance: (x, y),
                    done,
                    released,
                } = *dragged;
                // A hotkey may have shown another desktop.
                let is_on_screen = self.state.is_on_screen(node);
                if is_on_screen && !self.locked && done != (x, y) {
                    self.state.drag(node, drag, (x - done.0, y - done.1), at);
                    dragged.done = (x, y);
                }
                if released || !is_on_screen || self.locked {
                    seat.proxy.op_end();
                    pointer.dragged = None;
                    self.state.note_drag(node, action, false);
                }
                continue;
            }
            let window = pointer.window.as_ref();
            let window = window.and_then(|proxy| self.windows.iter().find(|w| w.proxy == *proxy));
            let Some(node) = window.and_then(|window| window.node) else {
                continue;
            };
            // One on a desktop that slides away would bring it back.
            if self.locked || !self.state.is_on_screen(node) {
                continue;
            }
            if let Some(button) = pressed {
                let action = actions[button];
                if action == PointerAction::Focus {
                    self.state.focus(node);
                    seat.chosen = true;
                } else if let Some(drag) = self.state.start_drag(node, action, at) {
                    seat.proxy.op_start_pointer();
                    self.state.note_drag(node, action, true);
                    pointer.dragged = Some(Dragged {
                        node,
                        action,
                        drag,
                        distance: (0, 0),
                        done: (0, 0),
                        released: false,
                    });
                }
            } else if (entered && moved) || awaited == Some(node) {
                let glide = window.and_then(|window| window.glide);
                let monitor = self.state.monitor_of(node);
                let slides = monitor.is_some_and(|id| self.slides.contains_key(&id));
                if slides || glide.is_some_and(|glide| glide.is_moving()) {
                    // It may only pass below the pointer. There is another sequence
                    // when it arrives.
                    pointer.awaited = Some(node);
                } else {
                    self.state.focus_with_pointer(node);
                }
            }
        }
    }

    /// Runs what belongs to a key, and returns whether to repeat that while the key
    /// is held.
    pub(super) fn key(&mut self, key: Key, released: bool) -> bool {
        // It may have been on its way when the session locked.
        if self.locked && !self.hotkeys.wanted_on_lock_screen().contains(&key) {
            return false;
        }
        if self.chain_ends.is_some_and(|end| end <= Instant::now()) {
            self.abort_chain();
        }
        let hotkey = self.hotkeys.key(key, released);
        let is_single = hotkey.map(|hotkey| {
            spawn::run(&hotkey.command, &self.socket);
            hotkey.chain.len() == 1
        });
        // A chain that repeats its last key has no end but Escape.
        let is_locked = self.hotkeys.is_locked();
        let waits = self.hotkeys.in_chain() && !is_locked;
        self.chain_ends = waits.then(|| Instant::now() + CHAIN_TIMEOUT);
        !released && is_single.is_some_and(|is_single| is_single || is_locked)
    }

    pub(super) fn stop_repeat(&mut self, key: Key) {
        self.repeats.take_if(|(repeated, _)| *repeated == key);
    }

    pub(super) fn abort_chain(&mut self) {
        self.hotkeys.abort();
        self.chain_ends = None;
    }

    /// Sent every time. When an X11 menu closes, river has no focus and starts a
    /// manage sequence to get it back, but does not say so.
    pub(super) fn update_focus(&mut self) {
        let focused = self.state.focused();
        let window = self
            .windows
            .iter()
            .find(|w| focused.is_some() && w.node == focused);
        let mut told = Vec::new();
        for seat in &mut self.seats {
            let chosen = std::mem::take(&mut seat.chosen);
            let is_new = focused.is_some() && seat.focused != focused;
            // River takes the focus from the window for these.
            let is_free = !self.locked && seat.layer_focus == LayerFocus::None;
            if std::mem::replace(&mut seat.is_free, is_free) != is_free {
                told.extend(focused);
            }
            // A bar or menu keeps it until there is a reason to take it back.
            if seat.layer_focus == LayerFocus::Shared && !is_new && !chosen {
                continue;
            }
            let old = std::mem::replace(&mut seat.focused, focused);
            if old != focused {
                told.extend(old.into_iter().chain(focused));
            }
            match window {
                Some(window) => seat.proxy.focus_window(&window.proxy),
                None => seat.proxy.clear_focus(),
            }
        }
        for node in told {
            self.note_told(node, "focus");
        }
    }
}
