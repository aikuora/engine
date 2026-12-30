//! Interface trees: the declarative tree a person is shown, kept by the platform with its version,
//! which an app draws with its own components and answers by a node and that version. An approval's
//! tree is built once, from its step's declaration, its facts and the texts the builder wrote; it is
//! shown in the session whose run waits, or through the approval's route, and neither the model nor
//! a tool writes it. A list is one tree for several
//! approvals, each call in it with every fact. A screen is another tree, which a model shows in its session with `show`: it is
//! checked, written as an A2UI message by the platform, and kept with its text form. Its schema in the platform API is generated from its types. Its public
//! interface is what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;

pub use adapters::data::{SchemaCheck, check_schema};
pub use adapters::postgres::PgTrees;
pub use application::{check_screen, keep_screen, newest_tree, screens, show_list, show_tree};
pub use domain::list::{LIST_WRITES_MAX, list_trees};
pub use domain::screen::{
    COMPONENT, Component, FORMATS, KINDS, Refused, SHOW, Screen, cut, message, text,
};
pub use domain::{
    Action, FIRST_VERSION, InterfaceTree, Node, Shown, Travel, example_tree, shown_facts,
};
pub use ports::KeptScreen;
