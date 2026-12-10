// Copyright Proa Labs, Inc.
// SPDX-License-Identifier: Apache-2.0

use std::{env, path::PathBuf};

fn main() {
    let manifest_dir = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let docs_dir = manifest_dir.join("src/docs");
    let blog_dir = manifest_dir.join("src/blog");

    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-changed=fonts");
    println!("cargo:rerun-if-changed=public/fonts");
    println!("cargo:rerun-if-changed=proa-fonts.lock");
    let fonts =
        proa_fonts_build::collect::CollectOptions::from_build_env().expect("cargo build env");
    proa_fonts_build::collect::run(&fonts).expect("collect marketing fonts");

    let markdown = proa_docs_build::MarkdownPipeline::default()
        .code_highlighting(proa_docs_build::CodeHighlight::new())
        .mdx(proa_docs_build::MdxConfig::proa());

    let config = proa_docs_build::Config::new()
        .source(
            proa_docs_build::DocsSource::new(docs_dir)
                .out_dir_name("docs")
                .base_path("/docs")
                .site_name("Proa Docs")
                .markdown(markdown.clone()),
        )
        .source(
            proa_docs_build::DocsSource::new(blog_dir)
                .out_dir_name("blog")
                .base_path("/blog")
                .site_name("Proa Blog")
                .schema(
                    proa_docs_build::PageSchema::new()
                        .required_string("title")
                        .required_string("description")
                        .required_string("author")
                        .required_string("date")
                        .optional_string("category")
                        .optional_string("cover")
                        .optional_string("cover_title"),
                )
                .search(proa_docs_build::SearchConfig::disabled())
                .markdown(markdown),
        );

    proa_docs_build::compile(config);
}
