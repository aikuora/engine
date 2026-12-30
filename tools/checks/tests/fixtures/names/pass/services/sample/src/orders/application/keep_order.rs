use super::super::domain::order::Order;
use super::super::ports::order_store::OrderStore;

pub fn keep_order(store: &impl OrderStore, order: &Order) {
    store.keep(order);
}
