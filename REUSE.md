# Donor provenance

The old source remains untouched. Initial audit inspected selected implementation files, not all 1,499 files.

| Donor revision (tree observed) | Files | Status |
|---|---|---|
| superflow-2 0764680ff8581ae8f7adfcfc18e8cfb7c7ed1bab | FeatureOnboarding/OnboardingModels.swift, OnboardingViewModel.swift, OnboardingPresentation.swift; PermissionsKit/SystemPermissionGate.swift | Flow and native permission queries adapted; native tests pending |
| shaders-studio 7c3a9fd29ccedadd49da7080bc77c9e86157063b | src/render/art.ts | Material copied from donor, composed with new depth pass; GPU render unverified |
| design-taste-skills 606f04636bc8e1e156095195e0ded0c0ad0df383 | custom-cursor.html | Standard SVG cursor pack extracted |
| Jupiter fd462b5b1060c40c0d53e34577a4369922179322 | Jupiter/Sources/Jupiter/NotchPanel.swift, Design/NotchSupport.swift | Inspected; port in B |
| pine c646d7c0b9fcf851bb895fa2272989d51fe2b833 | src-tauri/src/audio.rs, audio_spool.rs, DESIGN.md | Inspected; port in B |
| Sound-Library fc2672d0975f985e6e6ad4502afdf08f1c1138a1 | licenses/sound-collection.md, catalog/manifest | License review started; audio selection/listening pending |

Do not call donor code validated solely because it exists. Check pinned commit identity before further porting (the audit recorded tree references). For every copied asset preserve applicable attribution and licensing.
