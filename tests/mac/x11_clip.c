#include <X11/Xatom.h>
#include <X11/Xlib.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { PART = 50000 };

static Display *display;
static Window window;

static Atom named(const char *name) {
    return XInternAtom(display, name, False);
}

static void tell(XSelectionRequestEvent *request) {
    XEvent answer = {.xselection = {.type = SelectionNotify,
                                    .requestor = request->requestor,
                                    .selection = request->selection,
                                    .target = request->target,
                                    .property = request->property,
                                    .time = request->time}};
    XSendEvent(display, request->requestor, False, 0, &answer);
}

static void give_kinds(XSelectionRequestEvent *request) {
    Atom kind = named("UTF8_STRING");
    XChangeProperty(display, request->requestor, request->property, XA_ATOM, 32, PropModeReplace,
                    (unsigned char *)&kind, 1);
    tell(request);
}

static void give_in_parts(XSelectionRequestEvent *request, const char *text, long length) {
    XSelectInput(display, request->requestor, PropertyChangeMask);
    XChangeProperty(display, request->requestor, request->property, named("INCR"), 32,
                    PropModeReplace, (unsigned char *)&length, 1);
    tell(request);
    for (long sent = 0, part = 1; part > 0; sent += part) {
        XEvent event;
        do
            XWindowEvent(display, request->requestor, PropertyChangeMask, &event);
        while (event.xproperty.state != PropertyDelete);
        part = length - sent < PART ? length - sent : PART;
        XChangeProperty(display, request->requestor, request->property, request->target, 8,
                        PropModeReplace, (unsigned char *)text + sent, part);
    }
    XFlush(display);
}

static void offer(const char *text, long length) {
    XSetSelectionOwner(display, named("CLIPBOARD"), window, CurrentTime);
    for (;;) {
        XEvent event;
        XNextEvent(display, &event);
        if (event.type == SelectionClear)
            return;
        if (event.type != SelectionRequest)
            continue;
        XSelectionRequestEvent *request = &event.xselectionrequest;
        if (request->target == named("UTF8_STRING"))
            give_in_parts(request, text, length);
        else
            give_kinds(request);
    }
}

static void take(const char *target) {
    Atom property = named("TAKEN");
    XConvertSelection(display, named("CLIPBOARD"), named(target), property, window, CurrentTime);
    XEvent event;
    do
        XNextEvent(display, &event);
    while (event.type != SelectionNotify);
    if (!event.xselection.property) {
        printf("refused\n");
        return;
    }
    Atom kind;
    int bits;
    unsigned long count, rest;
    unsigned char *data;
    XGetWindowProperty(display, window, property, 0, 1 << 20, True, AnyPropertyType, &kind, &bits,
                       &count, &rest, &data);
    if (bits == 8)
        printf("took %.*s\n", (int)count, data);
    else
        printf("took %lu kinds\n", count);
}

int main(int count, char **words) {
    display = XOpenDisplay(0);
    window = XCreateSimpleWindow(display, DefaultRootWindow(display), 0, 0, 1, 1, 0, 0, 0);
    if (count == 3 && !strcmp(words[1], "offer")) {
        long length = atol(words[2]);
        char *text = malloc(length);
        memset(text, 'x', length);
        offer(text, length);
    } else if (count == 3)
        take(words[2]);
    return 0;
}
