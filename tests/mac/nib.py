import plistlib
import sys

RESIZABLE = 18
VISIBLE = 256
IN_WINDOW = 268
HIDDEN = 1 << 31
COMMAND = 1 << 20
SHOWS_BORDER = 1 << 23


class Archive:
    def __init__(self):
        self.objects = ["$null"]
        self.classes = {}

    def add(self, value):
        self.objects.append(value)
        return plistlib.UID(len(self.objects) - 1)

    def new(self, class_name, **fields):
        if class_name not in self.classes:
            description = {"$classname": class_name, "$classes": [class_name, "NSObject"]}
            self.classes[class_name] = self.add(description)
        values = {
            key: self.add(value) if isinstance(value, str) else value
            for key, value in fields.items()
        }
        return self.add({"$class": self.classes[class_name], **values})

    def array(self, *items):
        return self.new("NSArray", **{"NS.objects": list(items)})

    def outlet(self, source, destination, label):
        return self.new(
            "NSNibOutletConnector", NSSource=source, NSDestination=destination, NSLabel=label
        )

    def action(self, source, destination, label):
        return self.new(
            "NSNibControlConnector", NSSource=source, NSDestination=destination, NSLabel=label
        )

    def color(self, components):
        return self.new("NSColor", NSColorSpace=1, NSRGB=components)

    def save(self, path, root):
        archive = {
            "$archiver": "NSKeyedArchiver",
            "$version": 100000,
            "$objects": self.objects,
            "$top": {"IB.objectdata": root},
        }
        with open(path, "wb") as file:
            plistlib.dump(archive, file, fmt=plistlib.FMT_BINARY)


def write_main_menu(path):
    nib = Archive()
    app = nib.new("NSCustomObject", NSClassName="NSApplication")
    boss = nib.new("NSCustomObject", NSClassName="Boss")
    view = nib.new(
        "NSCustomView",
        NSClassName="NibView",
        NSFrameSize="{500, 300}",
        NSvFlags=VISIBLE | RESIZABLE,
    )
    content = nib.new(
        "NSView", NSFrameSize="{500, 300}", NSvFlags=VISIBLE, NSSubviews=nib.array(view)
    )
    window = nib.new(
        "NSWindowTemplate",
        NSWindowClass="NSWindow",
        NSWindowRect="{{100, 100}, {500, 300}}",
        NSWindowStyleMask=15,
        NSWindowTitle="Aus der Datei",
        NSWindowView=content,
        NSWindowContentMinSize="{200, 100}",
    )

    save_item = nib.new("NSMenuItem", NSTitle="Save", NSKeyEquiv="s", NSKeyEquivModMask=COMMAND)
    separator = nib.new("NSMenuItem", NSIsSeparator=True, NSIsDisabled=True)
    file_menu = nib.new("NSMenu", NSTitle="File", NSMenuItems=nib.array(save_item, separator))
    file_item = nib.new("NSMenuItem", NSTitle="File", NSKeyEquiv="", NSSubmenu=file_menu)
    menu = nib.new(
        "NSMenu", NSTitle="Main", NSName="_NSMainMenu", NSMenuItems=nib.array(file_item)
    )

    root = nib.new(
        "NSIBObjectData",
        NSRoot=app,
        NSVisibleWindows=nib.array(),
        NSObjectsKeys=nib.array(boss, window, view, menu, save_item),
        NSConnections=nib.array(
            nib.outlet(app, boss, "delegate"),
            nib.outlet(boss, window, "window"),
            nib.outlet(boss, view, "mainView"),
            nib.action(save_item, boss, "save:"),
        ),
    )
    nib.save(path, root)


def write_panel(path):
    nib = Archive()
    boss = nib.new("NSCustomObject", NSClassName="Boss")
    label_cell = nib.new(
        "NSTextFieldCell",
        NSContents="Aus der zweiten Datei",
        NSSupport=nib.new("NSFont", NSName="Helvetica-Bold", NSSize=17.0),
        NSTextColor=nib.color(b"1 0 0\0"),
    )
    label = nib.new(
        "NSTextField",
        NSFrame="{{20, 150}, {260, 24}}",
        NSvFlags=IN_WINDOW,
        NSEnabled=True,
        NSCell=label_cell,
    )
    knob_cell = nib.new(
        "NSButtonCell",
        NSContents="Los",
        NSAuxButtonType=0,
        NSBezelStyle=1,
        NSButtonFlags=SHOWS_BORDER,
        NSKeyEquivalent="d",
    )
    knob = nib.new(
        "NSClassSwapper",
        NSClassName="Knob",
        NSOriginalClassName="NSButton",
        NSFrame="{{20, 100}, {120, 32}}",
        NSvFlags=IN_WINDOW,
        NSEnabled=True,
        NSCell=knob_cell,
    )
    inside = nib.new(
        "NSCustomView", NSClassName="NibView", NSFrame="{{10, 10}, {30, 30}}", NSvFlags=VISIBLE
    )
    box_content = nib.new(
        "NSView",
        NSFrame="{{0, 0}, {130, 110}}",
        NSvFlags=VISIBLE,
        NSSubviews=nib.array(inside),
    )
    box = nib.new(
        "NSBox",
        NSFrame="{{150, 20}, {130, 110}}",
        NSvFlags=IN_WINDOW,
        NSBoxType=4,
        NSBorderType=1,
        NSTitlePosition=0,
        NSBorderWidth2=2.0,
        NSFillColor2=nib.color(b"0 0 1\0"),
        NSBorderColor2=nib.color(b"0 1 0\0"),
        NSContentView=box_content,
        NSSubviews=nib.array(box_content),
    )
    hidden = nib.new(
        "NSTextField",
        NSFrame="{{20, 20}, {100, 20}}",
        NSvFlags=IN_WINDOW | HIDDEN,
        NSCell=nib.new("NSTextFieldCell", NSContents="nicht zu sehen"),
    )
    content = nib.new(
        "NSView",
        NSFrameSize="{300, 200}",
        NSvFlags=VISIBLE,
        NSSubviews=nib.array(label, knob, box, hidden),
    )
    panel = nib.new(
        "NSWindowTemplate",
        NSWindowClass="NSPanel",
        NSWindowRect="{{200, 200}, {300, 200}}",
        NSWindowStyleMask=3,
        NSWindowTitle="Tafel",
        NSWindowView=content,
    )
    extra = nib.new("NSCustomObject", NSClassName="Extra")

    parents = {
        panel: boss,
        content: panel,
        label: content,
        knob: content,
        box: content,
        box_content: box,
        inside: box_content,
        hidden: content,
        extra: boss,
    }
    root = nib.new(
        "NSIBObjectData",
        NSRoot=boss,
        NSVisibleWindows=nib.array(),
        NSObjectsKeys=nib.array(*parents.keys()),
        NSObjectsValues=nib.array(*parents.values()),
        NSConnections=nib.array(
            nib.outlet(boss, panel, "panel"),
            nib.outlet(boss, label, "label"),
            nib.action(knob, boss, "pressed:"),
        ),
    )
    nib.save(path, root)


write_main_menu(sys.argv[1])
write_panel(sys.argv[2])
