# Cohere Transcribe 2 runtime from CrispStrobe/CrispASR at d7603039063fe698f9c1de9e67f43611a986f6f3 (MIT).
set(COHERE_SOURCES
    ${CMAKE_CURRENT_SOURCE_DIR}/hushpen.cpp
    ${CMAKE_CURRENT_SOURCE_DIR}/cohere_v2.cpp
    ${CMAKE_CURRENT_SOURCE_DIR}/align.cpp
    ${CMAKE_CURRENT_SOURCE_DIR}/core/gguf_loader.cpp
    ${CMAKE_CURRENT_SOURCE_DIR}/core/mel.cpp)
target_sources(parakeet PRIVATE ${COHERE_SOURCES})
# gguf_loader.cpp needs ggml's private backend header; keep that path to these files only.
set_source_files_properties(${COHERE_SOURCES} DIRECTORY .. PROPERTIES INCLUDE_DIRECTORIES
    "${CMAKE_CURRENT_SOURCE_DIR};${CMAKE_CURRENT_SOURCE_DIR}/core;${CMAKE_CURRENT_SOURCE_DIR}/../../ggml/src")
