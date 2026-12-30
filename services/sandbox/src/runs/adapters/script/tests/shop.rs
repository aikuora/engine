//! A made-up shop, always the same, whose tools the scripts of the tests call in place of a
//! project's: 500 orders, 60 customers, 40 products, 240 tickets and their payments.

use std::future::{Future, ready};
use std::sync::{Arc, Mutex};

use serde_json::{Map, Value, json};

use super::super::super::super::domain::{AskedTogether, AskedTool, ScriptTool, ToolDecision};
use super::super::super::super::ports::{NotAsked, ScriptCalls};

const SHOP: &str = include_str!("../../../../../script/tests/shop.json");
const PAGE_ROWS: usize = 100;

/// The shop's tools, each with its input's fields.
const TOOLS: [(&str, &[&str]); 9] = [
    ("list_orders", &["page", "status", "customer_id"]),
    ("list_customers", &["page"]),
    ("list_tickets", &["page", "status"]),
    ("list_products", &[]),
    ("get_order", &["id"]),
    ("get_customer", &["id"]),
    ("export_payments", &[]),
    ("refund_order", &["id", "amount"]),
    ("tag_customer", &["id", "tag"]),
];

pub fn tools() -> Vec<ScriptTool> {
    TOOLS
        .iter()
        .map(|(name, fields)| ScriptTool {
            name: (*name).to_owned(),
            fields: fields.iter().map(|field| (*field).to_owned()).collect(),
            description: String::new(),
        })
        .collect()
}

/// The shop, and every tool asked of it; a change waits while `held`.
#[derive(Clone)]
pub struct Shop {
    data: Arc<Value>,
    asked: Arc<Mutex<Vec<AskedTool>>>,
    held: bool,
}

impl Shop {
    pub fn new() -> Self {
        Self {
            data: Arc::new(serde_json::from_str(SHOP).unwrap()),
            asked: Arc::default(),
            held: false,
        }
    }

    /// The shop whose changes wait for an approval.
    pub fn held() -> Self {
        Self {
            held: true,
            ..Self::new()
        }
    }

    pub fn asked(&self) -> Vec<AskedTool> {
        self.asked.lock().unwrap().clone()
    }

    fn answer(&self, asked: &AskedTool) -> Result<Value, String> {
        let tool = asked.tool.as_str();
        let input: Map<String, Value> = serde_json::from_str(&asked.input).unwrap();
        Ok(match tool {
            "list_orders" => self.page("orders", &input),
            "list_customers" => self.page("customers", &input),
            "list_tickets" => self.page("tickets", &input),
            "list_products" => json!({"rows": self.data["products"]}),
            "get_order" => self.found("orders", tool, &input)?,
            "get_customer" => self.found("customers", tool, &input)?,
            "export_payments" => json!({"csv": self.data["payments"]}),
            "refund_order" | "tag_customer" => json!({"id": input["id"]}),
            _ => return Err(format!("{tool}: there is no such tool")),
        })
    }

    /// The page of the rows of `table` that the other fields of `input` match.
    fn page(&self, table: &str, input: &Map<String, Value>) -> Value {
        let page = input.get("page").and_then(Value::as_u64).unwrap_or(1);
        let matches = |row: &&Value| {
            let mut fields = input.iter().filter(|(field, _)| *field != "page");
            fields.all(|(field, value)| row[field] == *value)
        };
        let rows: Vec<&Value> = self.data[table]
            .as_array()
            .unwrap()
            .iter()
            .filter(matches)
            .collect();
        let pages = rows
            .chunks(PAGE_ROWS)
            .nth(usize::try_from(page).unwrap() - 1);
        json!({"rows": pages.unwrap_or_default(), "pages": rows.len().div_ceil(PAGE_ROWS).max(1)})
    }

    fn found(&self, table: &str, tool: &str, input: &Map<String, Value>) -> Result<Value, String> {
        let id = input["id"].as_str().unwrap();
        let mut rows = self.data[table].as_array().unwrap().iter();
        let row = rows.find(|row| row["id"] == id);
        row.cloned()
            .ok_or_else(|| format!("{tool}: there is no `{id}`"))
    }
}

impl ScriptCalls for Shop {
    fn ask(
        &self,
        _: &str,
        asked: &AskedTool,
    ) -> impl Future<Output = Result<ToolDecision, NotAsked>> + Send {
        self.asked.lock().unwrap().push(asked.clone());
        let changes = asked.tool.starts_with("refund") || asked.tool.starts_with("tag");
        ready(Ok(match self.answer(asked) {
            _ if self.held && changes => ToolDecision::Wait,
            Ok(output) => ToolDecision::Returned(output.to_string()),
            Err(reason) => ToolDecision::Failed(reason),
        }))
    }

    /// Each input as a call of its own: a change waits while `held`, and any other ends.
    fn ask_together(
        &self,
        _: &str,
        asked: &AskedTogether,
    ) -> impl Future<Output = Result<ToolDecision, NotAsked>> + Send {
        let calls: Vec<AskedTool> = (asked.sequence..)
            .zip(&asked.inputs)
            .map(|(sequence, input)| AskedTool {
                sequence,
                tool: asked.tool.clone(),
                input: input.clone(),
            })
            .collect();
        self.asked.lock().unwrap().extend(calls.clone());
        let changes = asked.tool.starts_with("refund") || asked.tool.starts_with("tag");
        if self.held && changes {
            return ready(Ok(ToolDecision::Wait));
        }
        let ended = calls.iter().map(|call| match self.answer(call) {
            Ok(output) => json!({"state": "done", "output": output.to_string()}),
            Err(reason) => json!({"state": "failed", "error": reason}),
        });
        ready(Ok(ToolDecision::Returned(
            ended.collect::<Value>().to_string(),
        )))
    }
}
