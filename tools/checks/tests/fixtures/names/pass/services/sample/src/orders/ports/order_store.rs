use super::super::domain::order::Order;

pub trait OrderStore {
    fn keep(&self, order: &Order);
}
