//! Bindings generated from river's protocol files.
#![allow(
    clippy::all,
    missing_docs,
    non_upper_case_globals,
    unused_imports,
    reason = "this is generated code"
)]

pub mod window_management {
    use wayland_client;
    use wayland_client::protocol::*;

    pub mod interfaces {
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("../../protocol/river-window-management-v1.xml");
    }
    use interfaces::*;
    wayland_scanner::generate_client_code!("../../protocol/river-window-management-v1.xml");
}

pub mod xkb_bindings {
    use super::window_management::*;
    use wayland_client;

    mod interfaces {
        use crate::protocol::window_management::interfaces::*;
        wayland_scanner::generate_interfaces!("../../protocol/river-xkb-bindings-v1.xml");
    }
    use interfaces::*;
    wayland_scanner::generate_client_code!("../../protocol/river-xkb-bindings-v1.xml");
}

pub mod layer_shell {
    use super::window_management::*;
    use wayland_client;

    mod interfaces {
        use crate::protocol::window_management::interfaces::*;
        wayland_scanner::generate_interfaces!("../../protocol/river-layer-shell-v1.xml");
    }
    use interfaces::*;
    wayland_scanner::generate_client_code!("../../protocol/river-layer-shell-v1.xml");
}
