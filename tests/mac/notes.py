from gi.repository import Gio, GLib

NAME = "org.freedesktop.Notifications"
PATH = "/org/freedesktop/Notifications"
NOTE_ID = 5
INTERFACE = """
<node>
  <interface name="org.freedesktop.Notifications">
    <method name="Notify">
      <arg type="s" direction="in"/>
      <arg type="u" direction="in"/>
      <arg type="s" direction="in"/>
      <arg type="s" direction="in"/>
      <arg type="s" direction="in"/>
      <arg type="as" direction="in"/>
      <arg type="a{sv}" direction="in"/>
      <arg type="i" direction="in"/>
      <arg type="u" direction="out"/>
    </method>
  </interface>
</node>
"""


def press_default_action():
    pressed = GLib.Variant("(us)", (NOTE_ID, "default"))
    bus.emit_signal(None, PATH, NAME, "ActionInvoked", pressed)
    return False


def on_call(connection, sender, path, interface, method, arguments, call):
    print("service got", arguments.unpack(), flush=True)
    call.return_value(GLib.Variant("(u)", (NOTE_ID,)))
    GLib.timeout_add(100, press_default_action)


bus = Gio.bus_get_sync(Gio.BusType.SESSION)
interface = Gio.DBusNodeInfo.new_for_xml(INTERFACE).interfaces[0]
bus.register_object(PATH, interface, on_call, None, None)
Gio.bus_own_name_on_connection(bus, NAME, 0, None, None)
GLib.MainLoop().run()
