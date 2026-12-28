//! Each namespace accessor of `PoliPageClient` borrows the SDK client's own.

use poli_page_rocket::PoliPageClient;

#[test]
fn namespace_accessors_borrow_the_wrapped_clients_namespaces() {
    let sdk = poli_page::PoliPage::new("pp_sandbox_0123456789abcdef0123456789abcdef").unwrap();
    let client = PoliPageClient(sdk);
    assert!(std::ptr::eq(client.render(), &raw const client.0.render));
    assert!(std::ptr::eq(
        client.documents(),
        &raw const client.0.documents
    ));
    assert!(std::ptr::eq(client.auth(), &raw const client.0.auth));
}
