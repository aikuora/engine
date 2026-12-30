use super::super::domain::order::Order;
use super::super::ports::order_store::OrderStore;

pub struct PostgresOrderStore;

impl OrderStore for PostgresOrderStore {
    fn keep(&self, _: &Order) {}
}
