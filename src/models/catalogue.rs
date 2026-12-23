//! The list of the models, built into the program, so that it is there
//! without the internet.
//!
//! To add a model, add one entry to `ALL`. Every file is pinned: its address
//! names a revision by its full hash, and its size and SHA-256 are written
//! here. Hugging Face tells both without a download:
//! `https://huggingface.co/api/models/<repo>/tree/<revision>` lists each file
//! with its `size`, and each large file with its SHA-256 as `lfs.oid`. A small
//! text file has no `lfs` there: download it and hash it.

use super::languages::{ARABIC, ENGLISH, EUROPEAN, WHISPER};
use super::{DEFAULT, Kind, Model, RemoteFile};

/// In the order of the Models page: the English ones, then the ones for many
/// languages, then the ones for one other language.
///
/// All come from the sherpa-onnx project's pages on Hugging Face. There is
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
        id: "moonshine-tiny-en",
        name: "Moonshine tiny",
        author: "Moonshine AI (Useful Sensors)",
        licence: "MIT",
        languages: ENGLISH,
        description: "The smallest and the fastest, for a weak PC. It makes more mistakes.",
        source: "https://huggingface.co/csukuangfj2/sherpa-onnx-moonshine-tiny-en-quantized-2026-02-27",
        kind: Kind::Moonshine,
        files: &[
            RemoteFile {
                name: "encoder_model.ort",
                size: 13_281_600,
                sha256: "94e90a4654fc45cdfedb77c4c08e1739f48862998e58fada384b25118134f221",
                url: "https://huggingface.co/csukuangfj2/sherpa-onnx-moonshine-tiny-en-quantized-2026-02-27/resolve/d1e6c30921780b8508d04b492dfb3ce8a51605d4/encoder_model.ort",
                backup: None,
            },
            RemoteFile {
                name: "decoder_model_merged.ort",
                size: 30_412_256,
                sha256: "cf524c4862d36e9e5ab032eddc73637efd822d70e868ac575cf1a46e1e4708a0",
                url: "https://huggingface.co/csukuangfj2/sherpa-onnx-moonshine-tiny-en-quantized-2026-02-27/resolve/d1e6c30921780b8508d04b492dfb3ce8a51605d4/decoder_model_merged.ort",
                backup: None,
            },
            RemoteFile {
                name: "tokens.txt",
                size: 549_350,
                sha256: "2870d843e14c1e187bf1913a521562a63b53933814bd7f2145120468f494a049",
                url: "https://huggingface.co/csukuangfj2/sherpa-onnx-moonshine-tiny-en-quantized-2026-02-27/resolve/d1e6c30921780b8508d04b492dfb3ce8a51605d4/tokens.txt",
                backup: None,
            },
            RemoteFile {
                name: "LICENSE",
                size: 13_344,
                sha256: "6148d7574a6554b7379b633cfd4c4fe5840c3f548d13bc83e00b52dc6fa00abd",
                url: "https://huggingface.co/csukuangfj2/sherpa-onnx-moonshine-tiny-en-quantized-2026-02-27/resolve/d1e6c30921780b8508d04b492dfb3ce8a51605d4/LICENSE",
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
    Model {
        id: "parakeet-tdt-0.6b-v3",
        name: "Parakeet TDT 0.6B v3",
        author: "NVIDIA",
        licence: "CC-BY-4.0",
        languages: EUROPEAN,
        description: "European languages such as French, German and Spanish. It finds the \
                      language by itself. Needs more memory and time.",
        source: "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8",
        kind: Kind::Parakeet,
        files: &[
            RemoteFile {
                name: "encoder.int8.onnx",
                size: 653_312_901,
                sha256: "269c3819b33395c9a85b68afa6378d76cb52ccb2f38cb9e657285c23e0a1ebe8",
                url: "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/resolve/47ae16ffe8296c615b38407145d645adf5f9e8c0/encoder.int8.onnx",
                backup: None,
            },
            RemoteFile {
                name: "decoder.int8.onnx",
                size: 11_845_274,
                sha256: "0222a86147299d4dee90edf95b6d13827edb42ad8b7c9cf0b2582f030937c0b5",
                url: "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/resolve/47ae16ffe8296c615b38407145d645adf5f9e8c0/decoder.int8.onnx",
                backup: None,
            },
            RemoteFile {
                name: "joiner.int8.onnx",
                size: 6_355_277,
                sha256: "cbd02f3696e9944970111fb439d9c3fd365a80374565f13f2b9c7007d253fc98",
                url: "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/resolve/47ae16ffe8296c615b38407145d645adf5f9e8c0/joiner.int8.onnx",
                backup: None,
            },
            RemoteFile {
                name: "tokens.txt",
                size: 93_939,
                sha256: "d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d",
                url: "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/resolve/47ae16ffe8296c615b38407145d645adf5f9e8c0/tokens.txt",
                backup: None,
            },
        ],
    },
    Model {
        id: "whisper-base",
        name: "Whisper base",
        author: "OpenAI",
        licence: "MIT",
        languages: WHISPER,
        description: "Many languages in a small download. Slower than Moonshine, and weak with \
                      Arabic and with smaller languages.",
        source: "https://huggingface.co/csukuangfj/sherpa-onnx-whisper-base",
        kind: Kind::Whisper,
        files: &[
            RemoteFile {
                name: "encoder.int8.onnx",
                size: 29_120_534,
                sha256: "0b8fb1304b6109976038efff5ace81720e00386f3ff6b54ee8c75291ca0a1e11",
                url: "https://huggingface.co/csukuangfj/sherpa-onnx-whisper-base/resolve/bb53ee204431c90d314c1cc08d28d23e5b7927cc/base-encoder.int8.onnx",
                backup: None,
            },
            RemoteFile {
                name: "decoder.int8.onnx",
                size: 130_672_026,
                sha256: "9759d217388a01b3a4c7c15533201067b48ae819c4daafc8624e64b9409dc02d",
                url: "https://huggingface.co/csukuangfj/sherpa-onnx-whisper-base/resolve/bb53ee204431c90d314c1cc08d28d23e5b7927cc/base-decoder.int8.onnx",
                backup: None,
            },
            RemoteFile {
                name: "tokens.txt",
                size: 816_730,
                sha256: "b34b360dbb493e781e479794586d661700670d65564001f23024971d1f2fa126",
                url: "https://huggingface.co/csukuangfj/sherpa-onnx-whisper-base/resolve/bb53ee204431c90d314c1cc08d28d23e5b7927cc/base-tokens.txt",
                backup: None,
            },
        ],
    },
    Model {
        id: "whisper-small",
        name: "Whisper small",
        author: "OpenAI",
        licence: "MIT",
        languages: WHISPER,
        description: "Many languages, with far fewer mistakes than Whisper base. Slow on a \
                      weak PC.",
        source: "https://huggingface.co/csukuangfj/sherpa-onnx-whisper-small",
        kind: Kind::Whisper,
        files: &[
            RemoteFile {
                name: "encoder.int8.onnx",
                size: 112_442_483,
                sha256: "4cbe7b22fa9026b843b60a68640c747de05bafb1a11b57edc0e66c232d9f33a9",
                url: "https://huggingface.co/csukuangfj/sherpa-onnx-whisper-small/resolve/8f3c18b358db4d1f2fc1eae49d75cd20989e4309/small-encoder.int8.onnx",
                backup: None,
            },
            RemoteFile {
                name: "decoder.int8.onnx",
                size: 262_226_114,
                sha256: "acad50b5c782696e91b55914cc5ab4f756f1532f76e22aa6fc615f39fb69a8ee",
                url: "https://huggingface.co/csukuangfj/sherpa-onnx-whisper-small/resolve/8f3c18b358db4d1f2fc1eae49d75cd20989e4309/small-decoder.int8.onnx",
                backup: None,
            },
            RemoteFile {
                name: "tokens.txt",
                size: 816_730,
                sha256: "b34b360dbb493e781e479794586d661700670d65564001f23024971d1f2fa126",
                url: "https://huggingface.co/csukuangfj/sherpa-onnx-whisper-small/resolve/8f3c18b358db4d1f2fc1eae49d75cd20989e4309/small-tokens.txt",
                backup: None,
            },
        ],
    },
    Model {
        id: "whisper-large-v3-turbo",
        name: "Whisper large v3 turbo",
        author: "OpenAI",
        licence: "MIT",
        languages: WHISPER,
        description: "The most accurate here for many languages, Arabic among them. Large and \
                      slow: for a strong PC.",
        source: "https://huggingface.co/csukuangfj/sherpa-onnx-whisper-turbo",
        kind: Kind::Whisper,
        files: &[
            RemoteFile {
                name: "encoder.int8.onnx",
                size: 674_716_297,
                sha256: "b02dcdf54f348741e93fe732b67d933c8dcb6735655f710640143081db38878b",
                url: "https://huggingface.co/csukuangfj/sherpa-onnx-whisper-turbo/resolve/2ca6ff69fc878651b770880507669577ac41c2ff/turbo-encoder.int8.onnx",
                backup: None,
            },
            RemoteFile {
                name: "decoder.int8.onnx",
                size: 361_080_764,
                sha256: "20accd02388482eb3a46bd615631adfdc85e1eb2c7db9ea3f02a40ffe6b81547",
                url: "https://huggingface.co/csukuangfj/sherpa-onnx-whisper-turbo/resolve/2ca6ff69fc878651b770880507669577ac41c2ff/turbo-decoder.int8.onnx",
                backup: None,
            },
            RemoteFile {
                name: "tokens.txt",
                size: 816_730,
                sha256: "b34b360dbb493e781e479794586d661700670d65564001f23024971d1f2fa126",
                url: "https://huggingface.co/csukuangfj/sherpa-onnx-whisper-turbo/resolve/2ca6ff69fc878651b770880507669577ac41c2ff/turbo-tokens.txt",
                backup: None,
            },
        ],
    },
    Model {
        id: "moonshine-base-ar",
        name: "Moonshine base Arabic",
        author: "Moonshine AI (Useful Sensors)",
        licence: "Moonshine Community Licence",
        languages: ARABIC,
        description: "Fast and light, for Arabic only. For personal use: read its licence \
                      before you use it for work.",
        source: "https://huggingface.co/csukuangfj2/sherpa-onnx-moonshine-base-ar-quantized-2026-02-27",
        kind: Kind::Moonshine,
        files: &[
            RemoteFile {
                name: "encoder_model.ort",
                size: 31_326_824,
                sha256: "68e50ebe0317ce909f098044a5dda2a76e6b86dc882829a317771fbafc5826ae",
                url: "https://huggingface.co/csukuangfj2/sherpa-onnx-moonshine-base-ar-quantized-2026-02-27/resolve/00c1062f1b70e4da96658486f4fd79552d8bc22b/encoder_model.ort",
                backup: None,
            },
            RemoteFile {
                name: "decoder_model_merged.ort",
                size: 109_424_552,
                sha256: "8f272cb50818e28ad86bbffc21e1450a4d57155e95f099ca6a236f38f4d9eafb",
                url: "https://huggingface.co/csukuangfj2/sherpa-onnx-moonshine-base-ar-quantized-2026-02-27/resolve/00c1062f1b70e4da96658486f4fd79552d8bc22b/decoder_model_merged.ort",
                backup: None,
            },
            RemoteFile {
                name: "tokens.txt",
                size: 549_350,
                sha256: "2870d843e14c1e187bf1913a521562a63b53933814bd7f2145120468f494a049",
                url: "https://huggingface.co/csukuangfj2/sherpa-onnx-moonshine-base-ar-quantized-2026-02-27/resolve/00c1062f1b70e4da96658486f4fd79552d8bc22b/tokens.txt",
                backup: None,
            },
            RemoteFile {
                name: "LICENSE",
                size: 13_344,
                sha256: "6148d7574a6554b7379b633cfd4c4fe5840c3f548d13bc83e00b52dc6fa00abd",
                url: "https://huggingface.co/csukuangfj2/sherpa-onnx-moonshine-base-ar-quantized-2026-02-27/resolve/00c1062f1b70e4da96658486f4fd79552d8bc22b/LICENSE",
                backup: None,
            },
        ],
    },
];
