import sys

from gi.repository import Gio, GLib

POWER = ("org.freedesktop.UPower.PowerProfiles", "/org/freedesktop/UPower/PowerProfiles")
GAME_MODE = ("com.feralinteractive.GameMode", "/com/feralinteractive/GameMode")
INTERFACES = """
<node>
  <interface name="org.freedesktop.UPower.PowerProfiles">
    <method name="HoldProfile">
      <arg type="s" direction="in"/>
      <arg type="s" direction="in"/>
      <arg type="s" direction="in"/>
      <arg type="u" direction="out"/>
    </method>
  </interface>
  <interface name="com.feralinteractive.GameMode">
    <method name="RegisterGame">
      <arg type="i" direction="in"/>
      <arg type="i" direction="out"/>
    </method>
    <method name="UnregisterGame">
      <arg type="i" direction="in"/>
      <arg type="i" direction="out"/>
    </method>
  </interface>
</node>
"""


def on_call(connection, sender, path, interface, method, arguments, call):
    print(method, *arguments.unpack(), flush=True)
    kind = "(u)" if method == "HoldProfile" else "(i)"
    call.return_value(GLib.Variant(kind, (0,)))
    Gio.bus_watch_name_on_connection(
        bus, sender, 0, None, lambda *_: print("end of", method, flush=True)
    )


bus = Gio.bus_get_sync(Gio.BusType.SESSION)
wanted = {"power": POWER, "game": GAME_MODE}
for word in sys.argv[1:]:
    name, path = wanted[word]
    interface = Gio.DBusNodeInfo.new_for_xml(INTERFACES).lookup_interface(name)
    bus.register_object(path, interface, on_call, None, None)
    Gio.bus_own_name_on_connection(bus, name, 0, None, None)
print("ready", flush=True)
GLib.MainLoop().run()
