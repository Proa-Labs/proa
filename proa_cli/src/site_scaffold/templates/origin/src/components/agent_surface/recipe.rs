// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

//! Stable hooks for the agent-surface section.

pub mod base {
    pub const CURL_LINE: &str = "block wrap-anywhere pl-[14px] pr-[7.5em] py-[10px] border border-line-soft bg-bg2 text-ink text-[11px] tracking-[0]";
    pub const COPY_BUTTON: &str = "hv-cyan absolute right-[6px] top-1/2 -translate-y-1/2 min-h-[24px] border border-line-strong bg-bg2 [font-family:inherit] py-[3px] px-[9px] cursor-pointer text-ink text-[10px] tracking-[0.14em] uppercase";
    pub const TOOL_ROW: &str =
        "flex items-baseline gap-[10px] py-[8px] border-b border-line-hair text-[11px]";
}
