#![warn(clippy::wildcard_enum_match_arm)]

mod catalog;
mod connection;

pub use catalog::{
    Catalog, CatalogClient, CatalogService, Labels, LabelsClient, LabelsService, Rename, Storefront, Title,
};
pub use connection::{ALPN, PrintShop, connection};
