use super::adapters::postgres_order_store::PostgresOrderStore;
use super::application::keep_order::keep_order;
use super::domain::order::Order;

pub struct Orders {
    store: PostgresOrderStore,
}

impl Orders {
    pub fn keep(&self, order: &Order) {
        keep_order(&self.store, order);
    }
}
