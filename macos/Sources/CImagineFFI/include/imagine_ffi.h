#ifndef IMAGINE_FFI_H
#define IMAGINE_FFI_H

#ifdef __cplusplus
extern "C" {
#endif

void imagine_clean_tmpdir(void);
void imagine_clear_memory_cache(void);
char *imagine_import_paths(const char *paths_json);
char *imagine_optimize(const char *request_json);
char *imagine_source_preview(const char *request_json);
char *imagine_save_files(const char *request_json);
char *imagine_save_file(const char *request_json);
char *imagine_reext(const char *filename, const char *ext);
void imagine_free_string(char *ptr);

#ifdef __cplusplus
}
#endif

#endif /* IMAGINE_FFI_H */
