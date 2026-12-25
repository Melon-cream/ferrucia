use laravel::http::middleware::CacheHeaders;
use laravel::prelude::*;

pub fn routes(route: &mut Router) {
    route.view("/", "index").middleware(CacheHeaders::new().no_cache());
}
