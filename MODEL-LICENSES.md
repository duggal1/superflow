# Local inference weights

The application downloads weights directly from the pinned upstream repositories in `src-tauri/src/models.rs`. No weights are included in the application source.

* [NVIDIA Nemotron Speech Streaming English 0.6B](https://huggingface.co/nvidia/nemotron-speech-streaming-en-0.6b) uses the [NVIDIA Open Model License](https://www.nvidia.com/en-us/agreements/enterprise-software/nvidia-open-model-license/). The [560 ms INT8 ONNX export](https://huggingface.co/csukuangfj2/sherpa-onnx-nemotron-speech-streaming-en-0.6b-560ms-int8-2026-04-25) identifies NVIDIA's checkpoint as its source. Include the agreement and the required Notice when redistributing the model. “Licensed by NVIDIA Corporation under the NVIDIA Open Model License”.
* [Silero VAD v5](https://huggingface.co/runanywhere/silero-vad-v5) is marked MIT. Preserve the [upstream copyright and permission notice](https://github.com/snakers4/silero-vad/blob/master/LICENSE) in copies.
* [OpenWhispr Text Edit 0.8B](https://huggingface.co/OpenWhispr/openwhispr-text-edit-0.8b-GGUF) is [AGPL-3.0](https://huggingface.co/OpenWhispr/openwhispr-text-edit-0.8b-GGUF/blob/main/LICENSE). The publisher specifies source disclosure and attribution for application integrations and offers a commercial license for closed-source use. Resolve distribution terms before releasing a build. Direct downloads alone do not establish compliance.

The new model directory is `models/nemotron-en-v1`. The original files in `models/` remain available to the previous build. English uses the new native streaming recognizer. Existing multilingual installations can still select the previous recognizer for auto-detection, Hindi and Hinglish. English semantic editing is disabled in those modes.
