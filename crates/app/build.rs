fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon.ico");
    // L'icône et la version de l'exécutable Windows (explorateur, barre des
    // tâches épinglée, Propriétés → Détails ; FileDescription est le nom
    // affiché par le Gestionnaire des tâches). Vérifié sur la cible, pas
    // l'hôte : les compilations croisées marchent.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/icon.ico")
            .set("ProductName", "shellingUnicorns")
            .set("FileDescription", "shellingUnicorns")
            .set("CompanyName", "Ajustor")
            .set("LegalCopyright", "Licence MIT")
            .set("OriginalFilename", "shelling-unicorns.exe");
        // FileVersion et ProductVersion viennent de CARGO_PKG_VERSION
        // (winresource les remplit seul).
        if let Err(e) = res.compile() {
            // Sans compilateur de ressources, l'exe garde l'icône générique :
            // la compilation ne casse pas pour autant.
            println!("cargo:warning=icône de l'app non intégrée : {e}");
        }
    }
}
