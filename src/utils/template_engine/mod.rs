//! Mirrors the `cloudbaseinit.utils.template_engine` package.

pub mod base;
pub mod factory;
pub mod jinja2;

pub use base::{load_template, remove_template_definition, TemplateEngine};
pub use factory::get_template_engine;
pub use jinja2::{Jinja2TemplateEngine, MISSING_JINJA_VARIABLE};
