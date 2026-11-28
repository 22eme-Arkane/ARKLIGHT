// Interface Slint compilée avec le programme, comme dans ARKLIGHT : textes en français dans le
// code (@tr), traductions anglaises dans translations/en/LC_MESSAGES/arklight-live-ui.po.
fn main() {
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent-dark".into())
        .with_bundled_translations("translations")
        .with_default_translation_context(slint_build::DefaultTranslationContext::None);
    slint_build::compile_with_config("slint/app.slint", config).expect("interface Slint");
}
