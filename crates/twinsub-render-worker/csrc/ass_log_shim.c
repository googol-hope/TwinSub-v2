#include <ass/ass.h>
#include <stdarg.h>
#include <stddef.h>
#include <stdio.h>

typedef void (*twinsub_log_cb)(int level, const char *msg, size_t len, void *user_data);

typedef struct {
    twinsub_log_cb cb;
    void *user_data;
} TwinsubLogState;

static TwinsubLogState g_log_state = { NULL, NULL };

static void twinsub_ass_msg_bridge(int level, const char *fmt, va_list va, void *data) {
    (void)data;
    if (!g_log_state.cb || !fmt) {
        return;
    }
    char buf[512];
    int n = vsnprintf(buf, sizeof(buf), fmt, va);
    if (n <= 0) {
        return;
    }
    size_t len = (size_t)n;
    if (len >= sizeof(buf)) {
        len = sizeof(buf) - 1;
    }
    g_log_state.cb(level, buf, len, g_log_state.user_data);
}

void twinsub_ass_set_log_cb(ASS_Library *lib, twinsub_log_cb cb, void *user_data) {
    g_log_state.cb = cb;
    g_log_state.user_data = user_data;
    if (lib) {
        ass_set_message_cb(lib, twinsub_ass_msg_bridge, NULL);
    }
}
