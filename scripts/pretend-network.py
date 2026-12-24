"""A pretend NetworkManager, for testing without any Wi-Fi.

Run it inside `dbus-run-session`, with DBUS_SYSTEM_BUS_ADDRESS set to the
session's own address. Only what Companion uses is here. The right password for
every network is "correct horse".
"""
import dbus
import dbus.mainloop.glib
import dbus.service
from gi.repository import GLib

NM = "org.freedesktop.NetworkManager"
ROOT = "/org/freedesktop/NetworkManager"
PROPS = "org.freedesktop.DBus.Properties"
dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
bus = dbus.SessionBus()
name = dbus.service.BusName(NM, bus)


class Thing(dbus.service.Object):
    def __init__(self, path, **interfaces):
        super().__init__(bus, path)
        self.path, self.all = path, interfaces

    @dbus.service.method(PROPS, in_signature="ss", out_signature="v")
    def Get(self, interface, what):
        return self.all[interface.removeprefix(NM).strip(".") or "Root"][what]

    @dbus.service.method(PROPS, in_signature="s", out_signature="a{sv}")
    def GetAll(self, interface):
        return self.all.get(interface.removeprefix(NM).strip(".") or "Root", {})

    @dbus.service.method(PROPS, in_signature="ssv")
    def Set(self, interface, what, value):
        self.all[interface.removeprefix(NM).strip(".") or "Root"][what] = value


def point(number, ssid, strength, flags, wpa, rsn):
    about = {"Ssid": dbus.ByteArray(ssid.encode()), "Strength": dbus.Byte(strength), "Flags": dbus.UInt32(flags), "WpaFlags": dbus.UInt32(wpa), "RsnFlags": dbus.UInt32(rsn)}
    return Thing(f"{ROOT}/AccessPoint/{number}", AccessPoint=about)


points = [
    point(1, "Home Hub", 82, 1, 0, 0x188),
    point(2, "Home Hub", 40, 1, 0, 0x188),
    point(3, "Village Hall", 55, 0, 0, 0),
    point(4, "New Box", 61, 1, 0, 0x488),
    point(5, "University", 30, 1, 0, 0x288),
    point(6, "", 20, 0, 0, 0),
]


class Known(Thing):
    @dbus.service.method(f"{NM}.Settings.Connection", out_signature="a{sa{sv}}")
    def GetSettings(self):
        return self.settings

    @dbus.service.method(f"{NM}.Settings.Connection")
    def Delete(self):
        known.remove(self)
        self.remove_from_connection()


known, count = [], 0


def remember(ssid, right):
    global count
    count += 1
    new = Known(f"{ROOT}/Settings/{count}")
    new.right = right
    new.settings = {"connection": {"id": ssid, "type": "802-11-wireless"}, "802-11-wireless": {"ssid": dbus.ByteArray(ssid.encode())}}
    known.append(new)
    return new


class Settings(Thing):
    @dbus.service.method(f"{NM}.Settings", out_signature="ao")
    def ListConnections(self):
        return dbus.Array([each.path for each in known], signature="o")


class Wifi(Thing):
    @dbus.service.method(f"{NM}.Device.Wireless", out_signature="ao")
    def GetAllAccessPoints(self):
        return [each.path for each in points]

    @dbus.service.method(f"{NM}.Device.Wireless", in_signature="a{sv}")
    def RequestScan(self, _):
        GLib.timeout_add(700, lambda: self.all["Device.Wireless"].update(LastScan=dbus.Int64(self.all["Device.Wireless"]["LastScan"] + 1)))


wifi = Wifi(f"{ROOT}/Devices/1", Device={"DeviceType": dbus.UInt32(2), "State": dbus.UInt32(30)}, **{"Device.Wireless": {"ActiveAccessPoint": dbus.ObjectPath("/"), "LastScan": dbus.Int64(5)}})
cable = Thing(f"{ROOT}/Devices/2", Device={"DeviceType": dbus.UInt32(1), "State": dbus.UInt32(20)})


def join(path, right):
    device = wifi.all["Device"]
    device["State"] = dbus.UInt32(50)

    def done():
        device["State"] = dbus.UInt32(100 if right else 120)
        wifi.all["Device.Wireless"]["ActiveAccessPoint"] = dbus.ObjectPath(path if right else "/")
        manager.all["Root"]["Connectivity"] = dbus.UInt32(4 if right else 1)

    GLib.timeout_add(900, done)


class Manager(Thing):
    @dbus.service.method(NM, out_signature="ao")
    def GetDevices(self):
        return [wifi.path, cable.path]

    @dbus.service.method(NM, in_signature="ooo", out_signature="o")
    def ActivateConnection(self, connection, _device, _point):
        old = next(each for each in known if each.path == connection)
        ssid = bytes(old.settings["802-11-wireless"]["ssid"])
        join(next(each.path for each in points if bytes(each.all["AccessPoint"]["Ssid"]) == ssid), old.right)
        return dbus.ObjectPath(f"{ROOT}/ActiveConnection/1")

    @dbus.service.method(NM, in_signature="a{sa{sv}}oo", out_signature="oo")
    def AddAndActivateConnection(self, settings, _device, where):
        about = next(each for each in points if each.path == where).all["AccessPoint"]
        security = settings.get("802-11-wireless-security")
        if about["Flags"]:
            assert security["key-mgmt"] == ("sae" if about["RsnFlags"] & 0x400 else "wpa-psk"), security
        right = not about["Flags"] or security["psk"] == "correct horse"
        new = remember(bytes(about["Ssid"]).decode(), right)
        join(where, right)
        return new.path, dbus.ObjectPath(f"{ROOT}/ActiveConnection/1")


manager = Manager(ROOT, Root={"WirelessEnabled": dbus.Boolean(True), "Connectivity": dbus.UInt32(1)})
settings = Settings(f"{ROOT}/Settings")
print("ready", flush=True)
GLib.MainLoop().run()
