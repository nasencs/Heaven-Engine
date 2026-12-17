//! What this build is: release channel, build date and the version label the main menu shows.
//!
//! The build id (UTC date and time of the build) is written by `build.rs` at compile time. While [`RELEASE_CHANNEL`] is
//! [`ReleaseChannel::Prototype`], the main menu watermark adds the prototype label and notice;
//! switching it to [`ReleaseChannel::Stable`] removes both and shows the Cargo version instead.

/// How finished a build is declared to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReleaseChannel {
    /// Working prototype: everything is subject to change.
    Prototype,
    /// Declared stable: no prototype notice.
    // Not built yet: changing `RELEASE_CHANNEL` to it is the switch that removes the notice.
    #[allow(dead_code)]
    Stable,
}

/// The channel of this build. Change it here to declare the engine out of the prototype stage.
pub(crate) const RELEASE_CHANNEL: ReleaseChannel = ReleaseChannel::Prototype;

/// Build id, `YYYYMMDD.SSSSS`: UTC date and the seconds since midnight in hexadecimal, set by
/// `build.rs`.
pub(crate) const BUILD_ID: &str = env!("HEAVEN_BUILD_ID");

/// Cargo package version.
pub(crate) const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Notice shown under the watermark of a prototype build.
pub(crate) const PROTOTYPE_NOTICE: &str = "Remember, this build is just a working prototype of the \
    engine, featuring everything we\u{2019}ve programmed so far; it reflects our ideas of what we \
    think an ideal engine would be like.";

/// Version label, also the name of a published build: `Prototype 20261216.0A8C0` or `v0.1.0`.
pub(crate) fn version_label(channel: ReleaseChannel, build_id: &str) -> String {
    match channel {
        ReleaseChannel::Prototype => format!("Prototype {build_id}"),
        ReleaseChannel::Stable => format!("v{ENGINE_VERSION}"),
    }
}

/// Text after the engine name in the watermark, in parentheses.
pub(crate) fn watermark_version(channel: ReleaseChannel, build_id: &str) -> String {
    let label = version_label(channel, build_id);
    match channel {
        ReleaseChannel::Prototype => format!("({label}, everything is subject to change!)"),
        ReleaseChannel::Stable => format!("({label})"),
    }
}

/// The notice line under the watermark, if this channel has one.
pub(crate) fn watermark_notice(channel: ReleaseChannel) -> Option<&'static str> {
    (channel == ReleaseChannel::Prototype).then_some(PROTOTYPE_NOTICE)
}
