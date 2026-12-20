use mod_api::Hooks;

#[derive(Default)]
struct PickupNotifier;

#[mod_api::horizon_mod]
impl Hooks for PickupNotifier {}