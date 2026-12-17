// Logs HID reports between the official DNAfx GiT editor and the pedal.
// Injected with DYLD_INSERT_LIBRARIES, see run.sh. Output: $DNAFX_LOG, one line per report.
#include <IOKit/hid/IOHIDManager.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/time.h>
#include <unistd.h>

#define DYLD_INTERPOSE(_new, _old)                                                    \
    __attribute__((used)) static struct { const void *n; const void *o; }          \
        _interpose_##_old __attribute__((section("__DATA,__interpose"))) = {        \
            (const void *)&_new, (const void *)&_old};

static FILE *out(void) {
    static FILE *f;
    if (!f) {
        const char *path = getenv("DNAFX_LOG");
        f = fopen(path ? path : "/tmp/dnafx-hid.log", "a");
        if (f) setvbuf(f, NULL, _IOLBF, 0);
    }
    return f;
}

static void dump(const char *dir, const uint8_t *buf, CFIndex len) {
    FILE *f = out();
    if (!f) return;
    struct timeval tv;
    gettimeofday(&tv, NULL);
    fprintf(f, "%ld.%06d %s", (long)tv.tv_sec, (int)tv.tv_usec, dir);
    for (CFIndex i = 0; i < len; i++) fprintf(f, " %02x", buf[i]);
    fputc('\n', f);
}

static IOReturn my_SetReport(IOHIDDeviceRef dev, IOHIDReportType type, CFIndex id,
                             const uint8_t *report, CFIndex len) {
    dump("->", report, len);
    return IOHIDDeviceSetReport(dev, type, id, report, len);
}
DYLD_INTERPOSE(my_SetReport, IOHIDDeviceSetReport)

static IOHIDReportCallback app_callback;

static void my_input(void *ctx, IOReturn res, void *sender, IOHIDReportType type,
                     uint32_t id, uint8_t *report, CFIndex len) {
    dump("<-", report, len);
    if (app_callback) app_callback(ctx, res, sender, type, id, report, len);
}

static void my_RegisterInput(IOHIDManagerRef mgr, IOHIDReportCallback cb, void *ctx) {
    app_callback = cb;
    IOHIDManagerRegisterInputReportCallback(mgr, cb ? my_input : NULL, ctx);
}
DYLD_INTERPOSE(my_RegisterInput, IOHIDManagerRegisterInputReportCallback)

__attribute__((constructor)) static void loaded(void) {
    FILE *f = out();
    if (f) fprintf(f, "# hid-logger loaded in pid %d\n", getpid());
}
