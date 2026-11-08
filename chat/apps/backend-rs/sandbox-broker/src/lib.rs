//! The sandbox broker of `run_code` (K2 of chat-product-split-2026-11-07.md,
//! chat-product-split-k2-2026-11-08.md).
//!
//! The model's code runs in a throwaway container under gVisor (`runsc`), and
//! the chat server does not start it: starting a container is a word on docker's
//! socket, which is as good as root, and the chat server is not given it. It
//! asks this broker instead, over the broker's own Unix socket, to run this code
//! with these files under these limits ([`wire`], [`client`]). The broker:
//!
//! - answers only its clients (`SO_PEERCRED`: the chat server's user), before it
//!   reads a byte of the request;
//! - runs one image ([`wire::IMAGE`]) under one runtime ([`wire::RUNTIME`]) with
//!   one set of restrictions ([`docker`]); a request names none of them;
//! - holds each limit of a request to its own maximum ([`config::Maxima`]), and
//!   the containers at once to its own count;
//! - makes the run's workspace (a sized tmpfs), places the code and the inputs,
//!   and reads the outputs back without following what the run left
//!   ([`workspace`]);
//! - stops the container when the client goes away, when the run's time is up,
//!   and when it stops itself; and sweeps what a run left (the containers of its
//!   label, the run directories of its prefix) when it starts and every few
//!   minutes ([`broker::Broker::sweep`]).
//!
//! The isolation is the same set as before K2 (chat-code-execution-2026-09-24.md:
//! no network, a read-only image, `nobody`, no capability, sized memory, CPUs,
//! tasks, `/tmp` and workspace), with gVisor's kernel between the code and the
//! host's (gvisor-in-lxd-2026-11-07.md).

pub mod client;
pub mod wire;

#[cfg(feature = "broker")]
pub mod broker;
#[cfg(feature = "broker")]
pub mod config;
#[cfg(feature = "broker")]
pub mod docker;
#[cfg(feature = "broker")]
pub mod workspace;

#[cfg(all(test, feature = "broker"))]
mod tests;
