#![allow(clippy::all, non_camel_case_types, non_snake_case, unused_imports, unused_variables, dead_code, missing_docs)]
//! Huawei Cloud SDK for Rust.
//!
//! Service crates are re-exported under their service names and are enabled with Cargo
//! features, e.g. `huaweicloud-sdk-rust = { features = ["vpc", "ecs"] }`. The `full`
//! feature enables every generated service.

pub use huaweicloud_sdk_core as core;

#[cfg(feature = "aad")]
pub mod aad {
    pub use huaweicloud_sdk_aad::*;
}
#[cfg(feature = "agentarts")]
pub mod agentarts {
    pub use huaweicloud_sdk_agentarts::*;
}
#[cfg(feature = "agentidentity")]
pub mod agentidentity {
    pub use huaweicloud_sdk_agentidentity::*;
}
#[cfg(feature = "antiddos")]
pub mod antiddos {
    pub use huaweicloud_sdk_antiddos::*;
}
#[cfg(feature = "aom")]
pub mod aom {
    pub use huaweicloud_sdk_aom::*;
}
#[cfg(feature = "aos")]
pub mod aos {
    pub use huaweicloud_sdk_aos::*;
}
#[cfg(feature = "apig")]
pub mod apig {
    pub use huaweicloud_sdk_apig::*;
}
#[cfg(feature = "apm")]
pub mod apm {
    pub use huaweicloud_sdk_apm::*;
}
#[cfg(feature = "as")]
pub mod r#as {
    pub use huaweicloud_sdk_as::*;
}
#[cfg(feature = "astrozero")]
pub mod astrozero {
    pub use huaweicloud_sdk_astrozero::*;
}
#[cfg(feature = "bms")]
pub mod bms {
    pub use huaweicloud_sdk_bms::*;
}
#[cfg(feature = "cae")]
pub mod cae {
    pub use huaweicloud_sdk_cae::*;
}
#[cfg(feature = "cbh")]
pub mod cbh {
    pub use huaweicloud_sdk_cbh::*;
}
#[cfg(feature = "cbr")]
pub mod cbr {
    pub use huaweicloud_sdk_cbr::*;
}
#[cfg(feature = "cc")]
pub mod cc {
    pub use huaweicloud_sdk_cc::*;
}
#[cfg(feature = "cce")]
pub mod cce {
    pub use huaweicloud_sdk_cce::*;
}
#[cfg(feature = "ccm")]
pub mod ccm {
    pub use huaweicloud_sdk_ccm::*;
}
#[cfg(feature = "cdm")]
pub mod cdm {
    pub use huaweicloud_sdk_cdm::*;
}
#[cfg(feature = "cdn")]
pub mod cdn {
    pub use huaweicloud_sdk_cdn::*;
}
#[cfg(feature = "ces")]
pub mod ces {
    pub use huaweicloud_sdk_ces::*;
}
#[cfg(feature = "cfw")]
pub mod cfw {
    pub use huaweicloud_sdk_cfw::*;
}
#[cfg(feature = "cloudpond")]
pub mod cloudpond {
    pub use huaweicloud_sdk_cloudpond::*;
}
#[cfg(feature = "cloudrtc")]
pub mod cloudrtc {
    pub use huaweicloud_sdk_cloudrtc::*;
}
#[cfg(feature = "cloudtable")]
pub mod cloudtable {
    pub use huaweicloud_sdk_cloudtable::*;
}
#[cfg(feature = "cloudtest")]
pub mod cloudtest {
    pub use huaweicloud_sdk_cloudtest::*;
}
#[cfg(feature = "coc")]
pub mod coc {
    pub use huaweicloud_sdk_coc::*;
}
#[cfg(feature = "codeartsartifact")]
pub mod codeartsartifact {
    pub use huaweicloud_sdk_codeartsartifact::*;
}
#[cfg(feature = "codeartsbuild")]
pub mod codeartsbuild {
    pub use huaweicloud_sdk_codeartsbuild::*;
}
#[cfg(feature = "codeartscheck")]
pub mod codeartscheck {
    pub use huaweicloud_sdk_codeartscheck::*;
}
#[cfg(feature = "codeartsdeploy")]
pub mod codeartsdeploy {
    pub use huaweicloud_sdk_codeartsdeploy::*;
}
#[cfg(feature = "codeartside")]
pub mod codeartside {
    pub use huaweicloud_sdk_codeartside::*;
}
#[cfg(feature = "codeartspipeline")]
pub mod codeartspipeline {
    pub use huaweicloud_sdk_codeartspipeline::*;
}
#[cfg(feature = "codeartsrepo")]
pub mod codeartsrepo {
    pub use huaweicloud_sdk_codeartsrepo::*;
}
#[cfg(feature = "config")]
pub mod config {
    pub use huaweicloud_sdk_config::*;
}
#[cfg(feature = "cpcs")]
pub mod cpcs {
    pub use huaweicloud_sdk_cpcs::*;
}
#[cfg(feature = "cph")]
pub mod cph {
    pub use huaweicloud_sdk_cph::*;
}
#[cfg(feature = "cse")]
pub mod cse {
    pub use huaweicloud_sdk_cse::*;
}
#[cfg(feature = "csms")]
pub mod csms {
    pub use huaweicloud_sdk_csms::*;
}
#[cfg(feature = "css")]
pub mod css {
    pub use huaweicloud_sdk_css::*;
}
#[cfg(feature = "cts")]
pub mod cts {
    pub use huaweicloud_sdk_cts::*;
}
#[cfg(feature = "das")]
pub mod das {
    pub use huaweicloud_sdk_das::*;
}
#[cfg(feature = "dataartsstudio")]
pub mod dataartsstudio {
    pub use huaweicloud_sdk_dataartsstudio::*;
}
#[cfg(feature = "dbss")]
pub mod dbss {
    pub use huaweicloud_sdk_dbss::*;
}
#[cfg(feature = "dc")]
pub mod dc {
    pub use huaweicloud_sdk_dc::*;
}
#[cfg(feature = "dcc")]
pub mod dcc {
    pub use huaweicloud_sdk_dcc::*;
}
#[cfg(feature = "dcs")]
pub mod dcs {
    pub use huaweicloud_sdk_dcs::*;
}
#[cfg(feature = "ddm")]
pub mod ddm {
    pub use huaweicloud_sdk_ddm::*;
}
#[cfg(feature = "dds")]
pub mod dds {
    pub use huaweicloud_sdk_dds::*;
}
#[cfg(feature = "deh")]
pub mod deh {
    pub use huaweicloud_sdk_deh::*;
}
#[cfg(feature = "devstar")]
pub mod devstar {
    pub use huaweicloud_sdk_devstar::*;
}
#[cfg(feature = "dli")]
pub mod dli {
    pub use huaweicloud_sdk_dli::*;
}
#[cfg(feature = "dns")]
pub mod dns {
    pub use huaweicloud_sdk_dns::*;
}
#[cfg(feature = "drs")]
pub mod drs {
    pub use huaweicloud_sdk_drs::*;
}
#[cfg(feature = "dsc")]
pub mod dsc {
    pub use huaweicloud_sdk_dsc::*;
}
#[cfg(feature = "dws")]
pub mod dws {
    pub use huaweicloud_sdk_dws::*;
}
#[cfg(feature = "ecs")]
pub mod ecs {
    pub use huaweicloud_sdk_ecs::*;
}
#[cfg(feature = "eg")]
pub mod eg {
    pub use huaweicloud_sdk_eg::*;
}
#[cfg(feature = "eip")]
pub mod eip {
    pub use huaweicloud_sdk_eip::*;
}
#[cfg(feature = "elb")]
pub mod elb {
    pub use huaweicloud_sdk_elb::*;
}
#[cfg(feature = "eps")]
pub mod eps {
    pub use huaweicloud_sdk_eps::*;
}
#[cfg(feature = "er")]
pub mod er {
    pub use huaweicloud_sdk_er::*;
}
#[cfg(feature = "esw")]
pub mod esw {
    pub use huaweicloud_sdk_esw::*;
}
#[cfg(feature = "evs")]
pub mod evs {
    pub use huaweicloud_sdk_evs::*;
}
#[cfg(feature = "frs")]
pub mod frs {
    pub use huaweicloud_sdk_frs::*;
}
#[cfg(feature = "functiongraph")]
pub mod functiongraph {
    pub use huaweicloud_sdk_functiongraph::*;
}
#[cfg(feature = "ga")]
pub mod ga {
    pub use huaweicloud_sdk_ga::*;
}
#[cfg(feature = "gaussdb")]
pub mod gaussdb {
    pub use huaweicloud_sdk_gaussdb::*;
}
#[cfg(feature = "gaussdbfornosql")]
pub mod gaussdbfornosql {
    pub use huaweicloud_sdk_gaussdbfornosql::*;
}
#[cfg(feature = "gaussdbforopengauss")]
pub mod gaussdbforopengauss {
    pub use huaweicloud_sdk_gaussdbforopengauss::*;
}
#[cfg(feature = "ges")]
pub mod ges {
    pub use huaweicloud_sdk_ges::*;
}
#[cfg(feature = "hss")]
pub mod hss {
    pub use huaweicloud_sdk_hss::*;
}
#[cfg(feature = "iam")]
pub mod iam {
    pub use huaweicloud_sdk_iam::*;
}
#[cfg(feature = "iamaccessanalyzer")]
pub mod iamaccessanalyzer {
    pub use huaweicloud_sdk_iamaccessanalyzer::*;
}
#[cfg(feature = "identitycenter")]
pub mod identitycenter {
    pub use huaweicloud_sdk_identitycenter::*;
}
#[cfg(feature = "identitycenteroidc")]
pub mod identitycenteroidc {
    pub use huaweicloud_sdk_identitycenteroidc::*;
}
#[cfg(feature = "identitycenterportalapi")]
pub mod identitycenterportalapi {
    pub use huaweicloud_sdk_identitycenterportalapi::*;
}
#[cfg(feature = "identitycenterscim")]
pub mod identitycenterscim {
    pub use huaweicloud_sdk_identitycenterscim::*;
}
#[cfg(feature = "identitycenterstore")]
pub mod identitycenterstore {
    pub use huaweicloud_sdk_identitycenterstore::*;
}
#[cfg(feature = "image")]
pub mod image {
    pub use huaweicloud_sdk_image::*;
}
#[cfg(feature = "ims")]
pub mod ims {
    pub use huaweicloud_sdk_ims::*;
}
#[cfg(feature = "iotda")]
pub mod iotda {
    pub use huaweicloud_sdk_iotda::*;
}
#[cfg(feature = "iotdm")]
pub mod iotdm {
    pub use huaweicloud_sdk_iotdm::*;
}
#[cfg(feature = "iotedge")]
pub mod iotedge {
    pub use huaweicloud_sdk_iotedge::*;
}
#[cfg(feature = "ivs")]
pub mod ivs {
    pub use huaweicloud_sdk_ivs::*;
}
#[cfg(feature = "kafka")]
pub mod kafka {
    pub use huaweicloud_sdk_kafka::*;
}
#[cfg(feature = "kms")]
pub mod kms {
    pub use huaweicloud_sdk_kms::*;
}
#[cfg(feature = "kps")]
pub mod kps {
    pub use huaweicloud_sdk_kps::*;
}
#[cfg(feature = "live")]
pub mod live {
    pub use huaweicloud_sdk_live::*;
}
#[cfg(feature = "lts")]
pub mod lts {
    pub use huaweicloud_sdk_lts::*;
}
#[cfg(feature = "mastudio")]
pub mod mastudio {
    pub use huaweicloud_sdk_mastudio::*;
}
#[cfg(feature = "meeting")]
pub mod meeting {
    pub use huaweicloud_sdk_meeting::*;
}
#[cfg(feature = "metastudio")]
pub mod metastudio {
    pub use huaweicloud_sdk_metastudio::*;
}
#[cfg(feature = "modelarts")]
pub mod modelarts {
    pub use huaweicloud_sdk_modelarts::*;
}
#[cfg(feature = "moderation")]
pub mod moderation {
    pub use huaweicloud_sdk_moderation::*;
}
#[cfg(feature = "mpc")]
pub mod mpc {
    pub use huaweicloud_sdk_mpc::*;
}
#[cfg(feature = "mrs")]
pub mod mrs {
    pub use huaweicloud_sdk_mrs::*;
}
#[cfg(feature = "msgsms")]
pub mod msgsms {
    pub use huaweicloud_sdk_msgsms::*;
}
#[cfg(feature = "nat")]
pub mod nat {
    pub use huaweicloud_sdk_nat::*;
}
#[cfg(feature = "ocr")]
pub mod ocr {
    pub use huaweicloud_sdk_ocr::*;
}
#[cfg(feature = "oms")]
pub mod oms {
    pub use huaweicloud_sdk_oms::*;
}
#[cfg(feature = "organizations")]
pub mod organizations {
    pub use huaweicloud_sdk_organizations::*;
}
#[cfg(feature = "pangulargemodels")]
pub mod pangulargemodels {
    pub use huaweicloud_sdk_pangulargemodels::*;
}
#[cfg(feature = "projectman")]
pub mod projectman {
    pub use huaweicloud_sdk_projectman::*;
}
#[cfg(feature = "rabbitmq")]
pub mod rabbitmq {
    pub use huaweicloud_sdk_rabbitmq::*;
}
#[cfg(feature = "ram")]
pub mod ram {
    pub use huaweicloud_sdk_ram::*;
}
#[cfg(feature = "rc")]
pub mod rc {
    pub use huaweicloud_sdk_rc::*;
}
#[cfg(feature = "rds")]
pub mod rds {
    pub use huaweicloud_sdk_rds::*;
}
#[cfg(feature = "rfs")]
pub mod rfs {
    pub use huaweicloud_sdk_rfs::*;
}
#[cfg(feature = "rgc")]
pub mod rgc {
    pub use huaweicloud_sdk_rgc::*;
}
#[cfg(feature = "rms")]
pub mod rms {
    pub use huaweicloud_sdk_rms::*;
}
#[cfg(feature = "rocketmq")]
pub mod rocketmq {
    pub use huaweicloud_sdk_rocketmq::*;
}
#[cfg(feature = "scm")]
pub mod scm {
    pub use huaweicloud_sdk_scm::*;
}
#[cfg(feature = "secmaster")]
pub mod secmaster {
    pub use huaweicloud_sdk_secmaster::*;
}
#[cfg(feature = "servicestage")]
pub mod servicestage {
    pub use huaweicloud_sdk_servicestage::*;
}
#[cfg(feature = "sfsturbo")]
pub mod sfsturbo {
    pub use huaweicloud_sdk_sfsturbo::*;
}
#[cfg(feature = "sis")]
pub mod sis {
    pub use huaweicloud_sdk_sis::*;
}
#[cfg(feature = "smn")]
pub mod smn {
    pub use huaweicloud_sdk_smn::*;
}
#[cfg(feature = "smnglobal")]
pub mod smnglobal {
    pub use huaweicloud_sdk_smnglobal::*;
}
#[cfg(feature = "sms")]
pub mod sms {
    pub use huaweicloud_sdk_sms::*;
}
#[cfg(feature = "smsapi")]
pub mod smsapi {
    pub use huaweicloud_sdk_smsapi::*;
}
#[cfg(feature = "sts")]
pub mod sts {
    pub use huaweicloud_sdk_sts::*;
}
#[cfg(feature = "swr")]
pub mod swr {
    pub use huaweicloud_sdk_swr::*;
}
#[cfg(feature = "tics")]
pub mod tics {
    pub use huaweicloud_sdk_tics::*;
}
#[cfg(feature = "tms")]
pub mod tms {
    pub use huaweicloud_sdk_tms::*;
}
#[cfg(feature = "ucs")]
pub mod ucs {
    pub use huaweicloud_sdk_ucs::*;
}
#[cfg(feature = "versatile")]
pub mod versatile {
    pub use huaweicloud_sdk_versatile::*;
}
#[cfg(feature = "vod")]
pub mod vod {
    pub use huaweicloud_sdk_vod::*;
}
#[cfg(feature = "vpc")]
pub mod vpc {
    pub use huaweicloud_sdk_vpc::*;
}
#[cfg(feature = "vpcep")]
pub mod vpcep {
    pub use huaweicloud_sdk_vpcep::*;
}
#[cfg(feature = "vpn")]
pub mod vpn {
    pub use huaweicloud_sdk_vpn::*;
}
#[cfg(feature = "waf")]
pub mod waf {
    pub use huaweicloud_sdk_waf::*;
}
#[cfg(feature = "workspace")]
pub mod workspace {
    pub use huaweicloud_sdk_workspace::*;
}
#[cfg(feature = "workspaceapp")]
pub mod workspaceapp {
    pub use huaweicloud_sdk_workspaceapp::*;
}
