struct Kept;

impl super::ports::order_store::OrderStore for Kept {
    fn keep(&self, _: &super::domain::order::Order) {}
}
