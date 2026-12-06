//! Differential test of `capability_inspection.build_capability_inspection` and
//! `extension_catalog_inspection.build_extension_catalog_inspection` against the oracle dump
//! (`tools/pbase/dump_capinspect.py`): each case rebuilds its project tree at its recorded root
//! `{base}/<case>` under a fresh base of this run's own (no host path in the vectors), runs the
//! Project Explain pipeline up to the inspections and compares every inspection's canonical bytes,
//! or where the pipeline stops.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use pietto_capability::_project::capability_checking::PackageCapabilityRequirementsResult;
use pietto_capability::_project::capability_inspection::build_capability_inspection;
use pietto_capability::_project::capability_matrix::{
    CapabilityCheckingTargetContext, build_package_capability_checking_matrix,
};
use pietto_capability::_project::extension_catalog_availability::select_extension_catalog;
use pietto_capability::_project::extension_catalog_inspection::build_extension_catalog_inspection;
use pietto_capability::_project::extension_signature_provider::{
    ExtensionSignatureProviderContext, ExtensionSignatureProviderSelectionOccurrence,
};
use pietto_capability::_project::package_capability_requirements::_package_capability_requirement_binding;
use pietto_capability::_project::package_extension_signature_selectors::_package_extension_signature_requirement_selectors;
use pietto_capability::_project::project_capability_environment::{
    _build_project_capability_environment, ProjectCapabilityEnvironmentAuthority,
};
use pietto_package::_project::config::load_project_config;
use pietto_package::_project::package_inspection::{
    _build_package_inspection_fact_set, PackageInspectionOutcome,
};
use pietto_package::_project::package_load_plan::_build_package_load_plan;
use pietto_package::_project::package_loader::_load_root_package;
use pietto_package::_project::package_locator::_locate_root_package;
use pietto_package::py::{LoadedRootPackageOrVerifiedRootPackage, StrOrPath};
use pietto_project_core::_project::model::ProjectDiscoveryError;
use pietto_semantic::semantic::capability_facts::CapabilityDomain;
use pietto_semantic::semantic::extension_catalog::ExtensionCatalogTarget;
use pietto_semantic::semantic::extension_signature_requirements::ExtensionSignatureRequirementSelectors;
use pyvalue::json::{DumpsOptions, Key, Value as Json};
use pyvalue::{PyError, PyStr};
use sha2::{Digest, Sha256};

const FRAMES: u32 = 990;

fn get<'a>(line: &'a Json, key: &str) -> &'a Json {
    let Json::Object(pairs) = line else {
        panic!("object")
    };
    pairs
        .iter()
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
        .map(|(_, v)| v)
        .unwrap()
}

fn items(value: &Json) -> &[Json] {
    let Json::Array(items) = value else {
        panic!("array")
    };
    items
}

fn string(value: &Json) -> String {
    let Json::Str(s) = value else { panic!("str") };
    s.as_str().unwrap().to_owned()
}

fn text(value: Option<&str>) -> Json {
    value.map_or(Json::Null, |v| Json::Str(PyStr::from(v)))
}

fn s(value: &str) -> Json {
    text(Some(value))
}

fn arr(values: impl IntoIterator<Item = Json>) -> Json {
    Json::Array(values.into_iter().collect())
}

fn obj(key: &str, value: Json) -> Json {
    Json::Object(vec![(Key::Str(PyStr::from(key)), value)])
}

fn unhex(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect()
}

fn errors(errors: &[Arc<ProjectDiscoveryError>]) -> Json {
    arr(errors.iter().map(|e| {
        arr([
            s(e.kind.value()),
            s(&e.message),
            text(e.path.as_ref().map(|p| p.as_str().unwrap())),
        ])
    }))
}

/// `dump_capinspect.hexed`: hex up to 4 KiB, else "sha256:<digest>:<length>".
fn hexed(bytes: Result<Arc<[u8]>, PyError>) -> Json {
    match bytes {
        Ok(data) if data.len() <= 4096 => {
            s(&data.iter().map(|b| format!("{b:02x}")).collect::<String>())
        }
        Ok(data) => s(&format!(
            "sha256:{}:{}",
            Sha256::digest(&data)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>(),
            data.len()
        )),
        Err(error) => arr([s("raised"), s(error.kind.name()), s(&error.message)]),
    }
}

/// `_project_explain/runtime_builder.py:277` `_provider_context`, diagnostics as messages.
fn provider_context(
    package_position: usize,
    selectors: Option<&Arc<ExtensionSignatureRequirementSelectors>>,
    target: &pietto_capability::_project::project_capability_environment::ProjectEvaluatedCapabilityTarget,
    environment: &ProjectCapabilityEnvironmentAuthority,
) -> (Option<Arc<ExtensionSignatureProviderContext>>, Vec<String>) {
    let Some(selectors) = selectors.filter(|selectors| !selectors.occurrences.is_empty()) else {
        return (None, Vec::new());
    };
    let (mut selections, mut diagnostics) = (Vec::new(), Vec::new());
    for selector_occurrence in &selectors.occurrences {
        let requirement =
            &selectors.requirements.occurrences[selector_occurrence.requirement_position as usize];
        let extension_identity = requirement.key.extension.clone().unwrap();
        let overlays: Vec<_> = target
            .overlays
            .iter()
            .filter(|profile| {
                profile.target.extension_identity.as_deref() == Some(&extension_identity)
            })
            .collect();
        if overlays.len() != 1 {
            diagnostics.push(format!(
                "Project Explain package[{package_position}] target[{}] requirement[{}] has no exact \
                 project-owned extension release authority.",
                target.position, requirement.position
            ));
            continue;
        }
        let extension_release = overlays[0].target.extension_release.clone().unwrap();
        let selection = select_extension_catalog(
            &environment.extension_catalog_availability,
            &Arc::new(
                ExtensionCatalogTarget::new(
                    &target.database_family,
                    &target.database_release,
                    &extension_identity,
                    &extension_release,
                )
                .unwrap(),
            ),
            Some(&environment.project),
        )
        .unwrap();
        selections.push(Arc::new(
            ExtensionSignatureProviderSelectionOccurrence::new(requirement.position, selection)
                .unwrap(),
        ));
    }
    if !diagnostics.is_empty() {
        return (None, diagnostics);
    }
    (
        Some(Arc::new(
            ExtensionSignatureProviderContext::new(Arc::clone(selectors), selections).unwrap(),
        )),
        Vec::new(),
    )
}

/// One case's pipeline (`dump_capinspect.run`).
fn run(root: &Path) -> Json {
    let loaded = load_project_config(&StrOrPath::Path(root.to_path_buf()), FRAMES);
    if !loaded.errors.is_empty() {
        return obj("config", errors(&loaded.errors));
    }
    let (project, config, pinned) = (
        loaded.root.as_ref().unwrap(),
        loaded.config.as_ref().unwrap(),
        loaded.pinned_root.as_ref().unwrap(),
    );
    let location = _locate_root_package(pinned, config.root_package.as_ref().unwrap());
    if !location.ok() {
        return obj("locate", errors(&location.errors));
    }
    let load = _load_root_package(location.located_root.as_ref().unwrap(), FRAMES);
    if !load.ok() {
        let mut out = items(&errors(&load.errors)).to_vec();
        out.extend(
            load.diagnostics
                .iter()
                .map(|d| arr([s(&d.code), s(d.message.as_str().unwrap())])),
        );
        return obj("load", arr(out));
    }
    let root_package = LoadedRootPackageOrVerifiedRootPackage::LoadedRootPackage(Arc::clone(
        load.loaded_package.as_ref().unwrap(),
    ));
    let plan = Arc::new(_build_package_load_plan(&root_package, FRAMES));
    let facts = _build_package_inspection_fact_set(&plan).unwrap();
    if facts.inspection.outcome != PackageInspectionOutcome::Success {
        return obj("plan", s(facts.inspection.outcome.value()));
    }
    let environment_result = _build_project_capability_environment(project, config).unwrap();
    let Some(environment) = &environment_result.environment else {
        return obj("env", errors(&environment_result.errors));
    };
    let packages: Vec<_> = facts
        .inspection
        .packages
        .iter()
        .map(|p| p.entry.package.clone())
        .collect();
    let bindings: Vec<_> = packages
        .iter()
        .map(|p| _package_capability_requirement_binding(p).unwrap())
        .collect();
    let selectors: Vec<_> = packages
        .iter()
        .zip(&bindings)
        .map(|(p, b)| _package_extension_signature_requirement_selectors(p, b.as_ref()).unwrap())
        .collect();
    // `_package_contexts`
    let (mut contexts, mut diagnostics) = (Vec::new(), Vec::new());
    for (position, (binding, selected)) in bindings.iter().zip(&selectors).enumerate() {
        let extension_requirements = binding.as_ref().is_some_and(|binding| {
            binding
                .requirements
                .occurrences
                .iter()
                .any(|o| o.key.domain == CapabilityDomain::ExtensionSignature)
        });
        if !environment.targets.is_empty() && extension_requirements && selected.is_none() {
            contexts.push(Vec::new());
            diagnostics.push(format!(
                "Project Explain package[{position}] has EXTENSION_SIGNATURE requirements without \
                 schema-v3 typed selector authority."
            ));
            continue;
        }
        let mut package_contexts = Vec::new();
        for target in &environment.targets {
            let (provider, target_diagnostics) =
                provider_context(position, selected.as_ref(), target, environment);
            if target_diagnostics.is_empty() {
                package_contexts.push(Arc::new(
                    CapabilityCheckingTargetContext::new(
                        target.position,
                        Arc::clone(&target.composition),
                        Arc::clone(&environment.profile_availability),
                        provider,
                    )
                    .unwrap(),
                ));
            }
            diagnostics.extend(target_diagnostics);
        }
        contexts.push(package_contexts);
    }
    if !diagnostics.is_empty() {
        return obj("contexts", arr(diagnostics.iter().map(|d| s(d))));
    }
    let mut out = Vec::new();
    for ((package, binding), package_contexts) in packages.iter().zip(&bindings).zip(contexts) {
        let matrix =
            build_package_capability_checking_matrix(package, binding.as_ref(), package_contexts)
                .unwrap();
        let ext = matrix.columns.iter().map(|column| {
            match (
                &column.result,
                &column.context.extension_signature_provider_context,
            ) {
                (
                    PackageCapabilityRequirementsResult::PackageCapabilityRequirementsChecked(_),
                    Some(provider),
                ) if !provider.selectors.occurrences.is_empty() => hexed(
                    build_extension_catalog_inspection(provider)
                        .map(|f| Arc::clone(&f.canonical_bytes)),
                ),
                _ => Json::Null,
            }
        });
        let ext = arr(ext);
        let cap =
            hexed(build_capability_inspection(&matrix).map(|f| Arc::clone(&f.canonical_bytes)));
        out.push(Json::Object(vec![
            (Key::Str(PyStr::from("cap")), cap),
            (Key::Str(PyStr::from("ext")), ext),
        ]));
    }
    obj("packages", arr(out))
}

#[test]
fn capability_inspections_match_the_oracle() {
    let path = std::env::var("PIETTO_CAPINSPECT_VECTORS").unwrap_or_else(|_| {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/capinspect.vectors"
        )
        .to_owned()
    });
    let data = std::fs::read_to_string(path).unwrap();
    let dump = |j: &Json| {
        let options = DumpsOptions {
            ensure_ascii: false,
            sort_keys: true,
            ..DumpsOptions::default()
        };
        pyvalue::json::dumps(j, &options)
            .unwrap()
            .as_str()
            .unwrap()
            .to_owned()
    };
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("capinspect-oracle-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (mut failures, mut cells) = (0, 0);
    for line in data.lines() {
        let line = pyvalue::json_read::loads(
            &PyStr::from(line),
            &mut pyvalue::json_read::Hooks::default(),
        )
        .unwrap();
        let root = base.join(
            string(get(&line, "root"))
                .strip_prefix("{base}/")
                .expect("a {base}/<case> root"),
        );
        for file in items(get(&line, "files")) {
            let file = items(file);
            let path = root.join(string(&file[0]));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, unhex(&string(&file[1]))).unwrap();
        }
        let got = run(&root);
        std::fs::remove_dir_all(&root).unwrap();
        let want = get(&line, "out");
        // A cell is one inspection (or the stage where the case stops).
        let count = |out: &Json| match out {
            Json::Object(pairs) if matches!(&pairs[0].0, Key::Str(k) if k.as_str() == Some("packages")) => {
                items(&pairs[0].1)
                    .iter()
                    .map(|p| 1 + items(get(p, "ext")).len())
                    .sum()
            }
            _ => 1,
        };
        cells += count(want);
        if got != *want {
            failures += count(want);
            eprintln!(
                "case {}\n want {}\n got  {}",
                string(get(&line, "case")),
                dump(want),
                dump(&got)
            );
        }
    }
    let _ = std::fs::remove_dir_all(&base);
    eprintln!("capinspect: {} / {cells} cells equal", cells - failures);
    assert_eq!(failures, 0);
}
