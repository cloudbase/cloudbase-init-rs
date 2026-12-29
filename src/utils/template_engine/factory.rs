//! Mirrors `cloudbaseinit.utils.template_engine.factory`.

use crate::utils::template_engine::base::TemplateEngine;
use crate::utils::template_engine::jinja2::Jinja2TemplateEngine;

/// Return the first template engine that loads the user data, if any.
pub fn get_template_engine(user_data: &[u8]) -> Option<Box<dyn TemplateEngine>> {
    let engine = Jinja2TemplateEngine::new();
    if engine.matches(Some(user_data)) {
        log::info!("Using template engine: {}", engine.get_template_type());
        return Some(Box::new(engine));
    }
    None
}
