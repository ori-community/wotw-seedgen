use crate::seed_language::{
    output::UberStateEventBindings,
    simulate::{
        shop_state::ShopState, CloneSnapshot, ConditionValues, Heap, Simulation, Snapshot, Stack,
        UberStates,
    },
};

#[derive(Debug, Clone)]
pub struct WorldState {
    pub uber_states: UberStates,
    pub stack: Stack,
    pub heap: Heap,
    pub condition_values: CloneSnapshot<ConditionValues>,
    pub shops: CloneSnapshot<ShopState>,
}

impl WorldState {
    #[inline]
    pub fn new(uber_states: UberStates, event_bindings: &mut UberStateEventBindings) -> Self {
        let mut world_state = Self {
            uber_states,
            stack: Stack::default(),
            heap: Heap::default(),
            condition_values: CloneSnapshot::new(ConditionValues::default()),
            shops: CloneSnapshot::new(ShopState::default()),
        };

        for (index, event_binding) in event_bindings
            .get_mut_without_registering()
            .iter_mut()
            .enumerate()
        {
            world_state.register_event(&mut event_binding.event, index);
        }

        world_state
    }
}

impl Simulation for WorldState {
    fn world_state(&self) -> &WorldState {
        self
    }

    fn world_state_mut(&mut self) -> &mut WorldState {
        self
    }
}

impl Snapshot for WorldState {
    fn snapshot(&mut self) {
        self.uber_states.snapshot();
        self.condition_values.snapshot();
        self.shops.snapshot();
    }

    fn restore_snapshot(&mut self) {
        self.uber_states.restore_snapshot();
        self.condition_values.restore_snapshot();
        self.shops.restore_snapshot();
    }
}
