use utoipa::{
    Modify, OpenApi,
    openapi::security::{Http, HttpAuthScheme, SecurityScheme},
};

use crate::{
    dto::{CreateUserRequest, ListUsersResponse, UserResponse},
    error::{ErrorBody, ErrorResponse},
    handlers,
};

/// Generated OpenAPI document. Keep handler annotations in `handlers.rs` in
/// sync with the routes registered in `router.rs`.
#[derive(OpenApi)]
#[openapi(
    info(
        title = "Rust Starter Kit API",
        version = "0.1.0",
        description = "Tenant-scoped users API demonstrating the modular-monolith conventions."
    ),
    paths(handlers::create_user, handlers::list_users, handlers::get_user),
    components(schemas(
        CreateUserRequest,
        UserResponse,
        ListUsersResponse,
        ErrorResponse,
        ErrorBody
    )),
    modifiers(&SecurityAddon)
)]
pub struct ApiDoc;

struct SecurityAddon;

impl Modify for SecurityAddon {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let components = openapi.components.get_or_insert_with(Default::default);
        components.add_security_scheme(
            "bearer_auth",
            SecurityScheme::Http(Http::new(HttpAuthScheme::Bearer)),
        );
    }
}

pub fn swagger_ui() -> utoipa_swagger_ui::SwaggerUi {
    utoipa_swagger_ui::SwaggerUi::new("/docs").url("/api-docs/openapi.json", ApiDoc::openapi())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn document_lists_routes_and_bearer_scheme() {
        let document = serde_json::to_value(ApiDoc::openapi()).unwrap();
        let paths = document["paths"].as_object().unwrap();

        assert!(paths.contains_key("/v1/users"));
        assert!(paths.contains_key("/v1/users/{user_id}"));
        assert_eq!(
            document["components"]["securitySchemes"]["bearer_auth"]["scheme"],
            "bearer"
        );
    }
}
