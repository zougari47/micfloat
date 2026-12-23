//! The list of the models, built into the program, so that it is there
//! without the internet.
//!
//! To add a model, add one entry to `ALL`. Every file is pinned: its address
//! names a revision by its full hash, and its size and SHA-256 are written
//! here. Hugging Face tells both without a download:
//! `https://huggingface.co/api/models/<repo>/tree/<revision>` lists each file
//! with its `size`, and each large file with its SHA-256 as `lfs.oid`. A small
//! text file has no `lfs` there: download it and hash it.

use super::languages::ENGLISH;
use super::{DEFAULT, Kind, Model, RemoteFile};

/// In the order of the Models page.
///
/// Both come from the sherpa-onnx project's pages on Hugging Face. There is
/// no second source for single files: the project's GitHub releases hold the
/// same models, but only as archives.
pub const ALL: &[Model] = &[
    Model {
        id: DEFAULT,
        name: "Moonshine base",
        author: "Moonshine AI (Useful Sensors)",
        licence: "MIT",
        languages: ENGLISH,
        description: "Fast and light. The one to start with.",
        source: "https://huggingface.co/csukuangfj2/sherpa-onnx-moonshine-base-en-quantized-2026-02-27",
        kind: Kind::Moonshine,
        files: &[
            RemoteFile {
                name: "encoder_model.ort",
                size: 31_326_816,
                sha256: "7c66495948d0d08ec1af454cd4b5514862ae6511e94712a60e6d83eaec8dc8cf",
                url: "https://huggingface.co/csukuangfj2/sherpa-onnx-moonshine-base-en-quantized-2026-02-27/resolve/8f4d6c58c03d40bcea40043bb7120a878f2bbef6/encoder_model.ort",
                backup: None,
            },
            RemoteFile {
                name: "decoder_model_merged.ort",
                size: 109_424_400,
                sha256: "d9d7b333af34bc552580576ddcf248a1c6c839e0d3b43b09afb9376ed009899d",
                url: "https://huggingface.co/csukuangfj2/sherpa-onnx-moonshine-base-en-quantized-2026-02-27/resolve/8f4d6c58c03d40bcea40043bb7120a878f2bbef6/decoder_model_merged.ort",
                backup: None,
            },
            RemoteFile {
                name: "tokens.txt",
                size: 549_350,
                sha256: "2870d843e14c1e187bf1913a521562a63b53933814bd7f2145120468f494a049",
                url: "https://huggingface.co/csukuangfj2/sherpa-onnx-moonshine-base-en-quantized-2026-02-27/resolve/8f4d6c58c03d40bcea40043bb7120a878f2bbef6/tokens.txt",
                backup: None,
            },
            RemoteFile {
                name: "LICENSE",
                size: 13_344,
                sha256: "6148d7574a6554b7379b633cfd4c4fe5840c3f548d13bc83e00b52dc6fa00abd",
                url: "https://huggingface.co/csukuangfj2/sherpa-onnx-moonshine-base-en-quantized-2026-02-27/resolve/8f4d6c58c03d40bcea40043bb7120a878f2bbef6/LICENSE",
                backup: None,
            },
        ],
    },
    Model {
        id: "parakeet-tdt-0.6b-v2-en",
        name: "Parakeet TDT 0.6B v2",
        author: "NVIDIA",
        licence: "CC-BY-4.0",
        languages: ENGLISH,
        description: "More accurate. Needs more memory and time.",
        source: "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8",
        kind: Kind::Parakeet,
        files: &[
            RemoteFile {
                name: "encoder.int8.onnx",
                size: 652_282_309,
                sha256: "92a10bd9c23936ea0566c29f963bc57c2a5df4261b6a8921c39abea66557ca8b",
                url: "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8/resolve/84b478d541cdbf0c296a7ab5f1e20a6f8f998114/encoder.int8.onnx",
                backup: None,
            },
            RemoteFile {
                name: "decoder.int8.onnx",
                size: 7_257_753,
                sha256: "4d097bae3bac5c96018d5293ba39f1b657296102b142affda40378f38b020f41",
                url: "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8/resolve/84b478d541cdbf0c296a7ab5f1e20a6f8f998114/decoder.int8.onnx",
                backup: None,
            },
            RemoteFile {
                name: "joiner.int8.onnx",
                size: 1_739_080,
                sha256: "77a29f3e5ac7d37074e0af465391b80f314015d5b97f0f90c6c7767f1d56f428",
                url: "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8/resolve/84b478d541cdbf0c296a7ab5f1e20a6f8f998114/joiner.int8.onnx",
                backup: None,
            },
            RemoteFile {
                name: "tokens.txt",
                size: 9_384,
                sha256: "ec182b70dd42113aff6c5372c75cac58c952443eb22322f57bbd7f53977d497d",
                url: "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8/resolve/84b478d541cdbf0c296a7ab5f1e20a6f8f998114/tokens.txt",
                backup: None,
            },
        ],
    },
];
