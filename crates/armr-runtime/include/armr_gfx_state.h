#ifndef ARMR_GFX_STATE_H
#define ARMR_GFX_STATE_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
enum {
    ARMR_GL_STATE_BOOL=0, ARMR_GL_STATE_FLOAT=1, ARMR_GL_STATE_INT=2,
    ARMR_GL_STATE_INT64=3, ARMR_GL_STATE_INT_INDEX=4,
    ARMR_GL_STATE_INT64_INDEX=5, ARMR_GL_STATE_BOOL_INDEX=6
};
#define ARMR_GL_STATE_BAD_MEMORY UINT32_MAX
// Driver writes the actual typed state into synchronous scratch storage;
// capacity is measured in elements, not bytes. Rust owns guest layout.
typedef uint32_t (*ArmrStateQueryFn)(void*, uint32_t kind, uint32_t pname,
                                    uint32_t index, void*, size_t capacity);
typedef int32_t (*ArmrStateWriteFn)(void*, uint64_t guest, const void*, size_t);
uint32_t armr_state_query_v1(uint32_t kind, uint32_t pname, uint32_t index,
    uint64_t guest, void* ctx, ArmrStateQueryFn query, ArmrStateWriteFn write);
// Guest-visible GL errors are distinct pending flags per live real context.
// Repeated flags coalesce; take consumes one. Context zero never stores state.
typedef struct ArmrGlErrors ArmrGlErrors;
ArmrGlErrors* armr_gl_errors_new_v1(void);
void armr_gl_errors_drop_v1(ArmrGlErrors*);
void armr_gl_errors_latch_v1(ArmrGlErrors*,uint64_t context,uint32_t error);
uint32_t armr_gl_errors_take_v1(ArmrGlErrors*,uint64_t context);
void armr_gl_errors_forget_v1(ArmrGlErrors*,uint64_t context);
// Only explicit legacy fixed-function toggles may be ignored after driver INVALID_ENUM.
int32_t armr_gles_legacy_capability_v1(uint32_t capability);
// One table per real EGL context. VAO 0 is the default vertex array.
// A pointer is the original guest token (or VBO offset), never a host address.
typedef struct ArmrVertexTable ArmrVertexTable;
typedef struct ArmrVertexAttrib {
    int32_t size;
    uint32_t type;
    uint32_t normalized;
    int32_t stride;
    uint64_t pointer;
    uint32_t buffer_offset;
    uint32_t integer_attrib;
} ArmrVertexAttrib;
ArmrVertexTable* armr_vertex_table_new_v1(void);
void armr_vertex_table_drop_v1(ArmrVertexTable*);
void armr_vertex_table_set_v1(ArmrVertexTable*,uint32_t vao,uint32_t index,ArmrVertexAttrib value);
int32_t armr_vertex_table_get_v1(const ArmrVertexTable*,uint32_t vao,uint32_t index,ArmrVertexAttrib* out);
size_t armr_vertex_table_count_v1(const ArmrVertexTable*,uint32_t vao);
void armr_vertex_table_delete_vao_v1(ArmrVertexTable*,uint32_t vao);
uint32_t armr_vertex_table_next_client_v1(const ArmrVertexTable*,uint32_t vao,uint32_t from);
int32_t armr_client_index_bound_v1(uint32_t type,const uint8_t* bytes,size_t len,
    int32_t base,uint32_t restart,uint32_t* max_vertex);
// Shared shader/program names. State: absent=0, live=1, deletion requested=2.
enum { ARMR_SHADER_OBJECT=0, ARMR_PROGRAM_OBJECT=1 };
typedef struct ArmrShaderObjects ArmrShaderObjects;
ArmrShaderObjects* armr_shader_objects_new_v1(void);
void armr_shader_objects_drop_v1(ArmrShaderObjects*);
int32_t armr_shader_objects_register_v1(ArmrShaderObjects*,uint32_t kind,uint32_t name);
uint32_t armr_shader_objects_state_v1(const ArmrShaderObjects*,uint32_t kind,uint32_t name);
void armr_shader_objects_pending_v1(ArmrShaderObjects*,uint32_t kind,uint32_t name);
void armr_shader_objects_remove_v1(ArmrShaderObjects*,uint32_t kind,uint32_t name);
void armr_shader_objects_forget_v1(ArmrShaderObjects*,uint32_t kind);
size_t armr_shader_objects_count_v1(const ArmrShaderObjects*,uint32_t kind,int32_t pending_only);
size_t armr_shader_objects_copy_v1(const ArmrShaderObjects*,uint32_t kind,int32_t pending_only,uint32_t*,size_t);
// Framebuffers are local to a real context; renderbuffers share key zero.
typedef struct ArmrRenderNames ArmrRenderNames;
ArmrRenderNames* armr_render_names_new_v1(void);
void armr_render_names_drop_v1(ArmrRenderNames*);
int32_t armr_render_names_register_v1(ArmrRenderNames*,uint64_t scope,const uint32_t*,size_t);
int32_t armr_render_names_has_v1(const ArmrRenderNames*,uint64_t scope,uint32_t);
void armr_render_names_remove_v1(ArmrRenderNames*,uint64_t scope,uint32_t);
void armr_render_names_forget_v1(ArmrRenderNames*,uint64_t scope);
size_t armr_render_names_count_v1(const ArmrRenderNames*,uint64_t scope);
size_t armr_render_names_copy_v1(const ArmrRenderNames*,uint64_t scope,uint32_t*,size_t);
uint32_t armr_framebuffer_binding_pname_v1(uint32_t target);
// Texture images are per face and level in the shared object namespace.
// This tracks actual successful definitions, not speculative guest bindings.
typedef struct ArmrTextureLevels ArmrTextureLevels;
ArmrTextureLevels* armr_texture_levels_new_v1(void);
void armr_texture_levels_drop_v1(ArmrTextureLevels*);
void armr_texture_levels_forget_v1(ArmrTextureLevels*,uint32_t texture);
void armr_texture_levels_define_v1(ArmrTextureLevels*,uint32_t texture,uint32_t target,
    int32_t level,int32_t width,int32_t height);
void armr_texture_levels_generated_v1(ArmrTextureLevels*,uint32_t texture,uint32_t target);
int32_t armr_texture_levels_may_define_v1(const ArmrTextureLevels*,uint32_t texture,
    uint32_t target,int32_t level);
size_t armr_texture_levels_count_v1(const ArmrTextureLevels*,uint32_t texture);
uint32_t armr_texture_binding_pname_v1(uint32_t target);
// Buffer leases belong to a live shared GL object, not its current target.
typedef struct ArmrMappedBuffers ArmrMappedBuffers;
typedef struct ArmrMappedBuffer {
    uint64_t guest_address, offset, length;
    uint32_t access, reserved;
} ArmrMappedBuffer;
ArmrMappedBuffers* armr_mapped_buffers_new_v1(void);
void armr_mapped_buffers_drop_v1(ArmrMappedBuffers*);
int32_t armr_mapped_buffers_empty_v1(const ArmrMappedBuffers*);
int32_t armr_mapped_buffers_get_v1(const ArmrMappedBuffers*,uint32_t buffer,ArmrMappedBuffer*);
int32_t armr_mapped_buffers_insert_v1(ArmrMappedBuffers*,uint32_t buffer,ArmrMappedBuffer);
uint64_t armr_mapped_buffers_remove_v1(ArmrMappedBuffers*,uint32_t buffer);
uint64_t armr_mapped_buffers_pop_v1(ArmrMappedBuffers*);
uint32_t armr_map_buffer_oes_access_v1(uint32_t target,uint32_t access);
// Validate ES3 core map access and the bounded guest staging size.
uint32_t armr_buffer_map_plan_v1(uint64_t offset,uint64_t len,uint64_t capacity,uint32_t flags);
// Bounded byte span for a client-backed attribute on a nonempty draw.
// Returns 0 for invalid format/count/stride or a total over the staging budget.
size_t armr_client_attrib_span_v1(int32_t size, uint32_t type, int32_t stride,
    uint32_t max_vertex, uint32_t instances, uint32_t divisor, size_t already_staged);
// Vertex attribute getters: exact scalar metadata or four component current value.
// kinds 0=float, 1=int, 2=integer signed, 3=integer unsigned.
uint32_t armr_attrib_query_v1(uint32_t kind, uint32_t pname, uint32_t index,
    uint64_t guest, void* ctx, ArmrStateQueryFn query, ArmrStateWriteFn write);
#ifdef __cplusplus
}
#endif
#endif
