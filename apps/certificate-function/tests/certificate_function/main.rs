#![cfg(test)]
//! The function as hubs call it, with stand-ins for its table, its zone and Let's Encrypt.

mod acme;
mod api_gateway;
mod counted;
mod lets_encrypt;
mod refusing;
mod stand_ins;
mod turning_on;
