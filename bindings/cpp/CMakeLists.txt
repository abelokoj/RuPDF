cmake_minimum_required(VERSION 3.20)
project(RuPDF_CPP VERSION 0.1.0 LANGUAGES C CXX)

set(_rupdf_has_local_shared OFF)
if(EXISTS "${CMAKE_CURRENT_SOURCE_DIR}/rupdf_c.dll"
   OR EXISTS "${CMAKE_CURRENT_SOURCE_DIR}/librupdf_c.so"
   OR EXISTS "${CMAKE_CURRENT_SOURCE_DIR}/librupdf_c.dylib")
    set(_rupdf_has_local_shared ON)
endif()

set(_rupdf_has_local_static OFF)
if(EXISTS "${CMAKE_CURRENT_SOURCE_DIR}/rupdf_c.lib"
   OR EXISTS "${CMAKE_CURRENT_SOURCE_DIR}/librupdf_c.a")
    set(_rupdf_has_local_static ON)
endif()

set(_rupdf_default_link_static OFF)
if(_rupdf_has_local_static AND NOT _rupdf_has_local_shared)
    set(_rupdf_default_link_static ON)
endif()

option(RUPDF_BUILD_EXAMPLES "Build C11 and C++20 example programs" ON)
option(RUPDF_LINK_STATIC "Link against static librupdf_c instead of shared library" ${_rupdf_default_link_static})

set(RUPDF_RUST_PROFILE "release" CACHE STRING "Cargo build profile (debug or release)")
if(_rupdf_has_local_shared OR _rupdf_has_local_static)
    set(_rupdf_default_lib_dir "${CMAKE_CURRENT_SOURCE_DIR}")
else()
    set(_rupdf_default_lib_dir "${CMAKE_CURRENT_SOURCE_DIR}/target/${RUPDF_RUST_PROFILE}")
endif()
set(RUPDF_LIB_DIR "${_rupdf_default_lib_dir}"
    CACHE PATH "Directory containing compiled rupdf_c library")

if(RUPDF_LINK_STATIC)
    add_library(rupdf_c STATIC IMPORTED GLOBAL)
    if(WIN32)
        set(_rupdf_lib "${RUPDF_LIB_DIR}/rupdf_c.lib")
    else()
        set(_rupdf_lib "${RUPDF_LIB_DIR}/librupdf_c.a")
    endif()
    set_target_properties(rupdf_c PROPERTIES
        IMPORTED_LOCATION "${_rupdf_lib}"
        INTERFACE_COMPILE_DEFINITIONS "RUPDF_STATIC"
    )
    if(WIN32)
        set_property(TARGET rupdf_c APPEND PROPERTY INTERFACE_LINK_LIBRARIES
            ws2_32 userenv bcrypt ntdll advapi32)
    elseif(APPLE)
        set_property(TARGET rupdf_c APPEND PROPERTY INTERFACE_LINK_LIBRARIES
            "-framework Security" "-framework CoreFoundation" pthread dl m)
    else()
        set_property(TARGET rupdf_c APPEND PROPERTY INTERFACE_LINK_LIBRARIES pthread dl m)
    endif()
else()
    add_library(rupdf_c SHARED IMPORTED GLOBAL)
    if(WIN32)
        set_target_properties(rupdf_c PROPERTIES
            IMPORTED_LOCATION "${RUPDF_LIB_DIR}/rupdf_c.dll"
            IMPORTED_IMPLIB "${RUPDF_LIB_DIR}/rupdf_c.dll.lib"
        )
    elseif(APPLE)
        set_target_properties(rupdf_c PROPERTIES
            IMPORTED_LOCATION "${RUPDF_LIB_DIR}/librupdf_c.dylib"
        )
    else()
        set_target_properties(rupdf_c PROPERTIES
            IMPORTED_LOCATION "${RUPDF_LIB_DIR}/librupdf_c.so"
        )
    endif()
endif()

set_target_properties(rupdf_c PROPERTIES
    INTERFACE_INCLUDE_DIRECTORIES "${CMAKE_CURRENT_SOURCE_DIR}/include"
)
add_library(RuPDF::rupdf_c ALIAS rupdf_c)

add_library(rupdf_cpp INTERFACE)
target_compile_features(rupdf_cpp INTERFACE cxx_std_20)
target_include_directories(rupdf_cpp INTERFACE "${CMAKE_CURRENT_SOURCE_DIR}/include")
target_link_libraries(rupdf_cpp INTERFACE rupdf_c)
add_library(RuPDF::rupdf_cpp ALIAS rupdf_cpp)

if(RUPDF_BUILD_EXAMPLES AND EXISTS "${CMAKE_CURRENT_SOURCE_DIR}/examples/render_and_extract.c")
    add_executable(render_and_extract examples/render_and_extract.c)
    set_target_properties(render_and_extract PROPERTIES C_STANDARD 11 C_STANDARD_REQUIRED ON)
    target_link_libraries(render_and_extract PRIVATE RuPDF::rupdf_c)

    add_executable(pipeline examples/pipeline.cpp)
    target_link_libraries(pipeline PRIVATE RuPDF::rupdf_cpp)
endif()
