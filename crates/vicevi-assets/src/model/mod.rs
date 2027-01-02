pub mod collision;
pub mod drawable;
pub mod fragment;
pub mod glb;
pub mod vehicle;

pub use collision::{
    build_synthetic_bounds_zbd, build_synthetic_vehicle_zbn, collision_to_glb, decode_collision,
    CollisionOverlayData, CollisionShapeKind, CollisionShapeSummary, DecodedCollision,
};
pub use drawable::{
    decode_drawable_or_dict, DecodedBone, DecodedDrawable, DecodedGeometry, DecodedJointLimit,
    DecodedLod, DecodedMesh, DecodedShader, DrawableHeaderInfo, EmbeddedTexture, ShaderRole,
    ShaderTextureRef, NO_TEXTURE_HASH, PARAM_BUMP_TEX, PARAM_DIFFUSE_TEX, PARAM_SPEC_TEX,
    SHADER_VEHICLE_GLASS, SHADER_VEHICLE_PAINT,
};
pub use fragment::{
    build_synthetic_vehicle_zft, build_synthetic_wheel_zdr, decode_fragment, DecodedFragment,
    FragmentGroup, SyntheticWheelStyle,
};
pub use glb::{
    encode_glb, encode_scene_glb, GlbImage, GlbMaterial, GlbNodeData, GlbPrimitiveData,
    GlbSceneInput, ModelSummary,
};
pub use vehicle::{
    build_vehicle_studio_glb, classify_bone_category, composite_livery_over_albedo,
    detect_is_vehicle, pack_roughness_to_gltf_mr, BoneCategory, CompanionZtd, PaintRecipe,
    ResolvedTexture, RimOverrideSpec, StudioBoneInfo, StudioBuildParams, StudioLiveryInfo,
    StudioMaterialInfo, StudioPartInfo, StudioRimInfo, StudioTextureLink, TextureCatalog,
    TextureResolutionReport, TextureSourceKind, TtpfCatalogSource, VehicleExportOptions,
    VehicleStudioPayload,
};
