fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=windows/app.rc");
    println!("cargo:rerun-if-changed=../Resources/AppIcon-v1.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    assert_eq!(
        std::env::var("CARGO_CFG_TARGET_ENV").as_deref(),
        Ok("msvc"),
        "Windows releases require the MSVC toolchain"
    );
    let version = std::env::var("CARGO_PKG_VERSION").expect("package version");
    let numbers: Vec<u16> = version
        .split('.')
        .map(|part| part.parse().expect("three numeric version parts"))
        .collect();
    assert_eq!(numbers.len(), 3, "three numeric version parts");
    let major = numbers[0].to_string();
    let minor = numbers[1].to_string();
    let patch = numbers[2].to_string();
    embed_resource::compile_for(
        "windows/app.rc",
        ["candysign-desktop"],
        [
            format!("VERSION=\"{version}\""),
            format!("MAJOR={major}"),
            format!("MINOR={minor}"),
            format!("PATCH={patch}"),
        ],
    )
    .manifest_required()
    .expect("embed CandySign Windows resources");
}
