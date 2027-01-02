#!/usr/bin/env python3
"""Runs inside the virtual computer: its Bluetooth, with a keyboard and a pair
of headphones in the room. No radio: the kernel's own stand-in (/dev/vhci) and
Google's Bumble, which plays the controllers and the two things.

Lines in /run/bt/do, one at a time:
    type WORDS       the keyboard is typed on (by a US keyboard's letters)
    keyboard off|on  out of reach, back again
    headphones off|on
What happens is written to /run/bt/log.
"""
import asyncio
import os
import sys

from bumble import hci
from bumble.a2dp import A2DP_SBC_CODEC_TYPE, SbcMediaCodecInformation as Sbc, make_audio_sink_service_sdp_records
from bumble.avdtp import AVDTP_AUDIO_MEDIA_TYPE, Listener, MediaCodecCapabilities
from bumble.controller import Controller
from bumble.core import AdvertisingData, PhysicalTransport
from bumble.device import Device
from bumble.gatt import Characteristic, Descriptor, Service
from bumble.host import Host
from bumble.link import LocalLink
from bumble.pairing import PairingConfig, PairingDelegate
from bumble.transport.common import AsyncPipeSink

COMPUTER, KEYBOARD, HEADPHONES = (f"{n}:12:34:56:78:9{i}/P" for i, n in enumerate(("F0", "C2", "A4")))
ROOM = "/run/bt"
P, READ = Characteristic.Properties, Characteristic.READABLE
# A keyboard of six keys at a time, as every one of them describes itself (HID 1.11, E.6).
REPORT_MAP = bytes.fromhex("05010906a1018501050719e029e71500250175019508810295017508810195067508150025650507190029658100c0")


def log(*words):
    with open(f"{ROOM}/log", "a") as f:
        print(*words, file=f)


class Air(LocalLink):
    """Between the chips. Bumble's own takes everyone's address for a random one."""

    def send_acl_data(self, sender, to, transport, data):
        if transport != PhysicalTransport.LE:
            return super().send_acl_data(sender, to, transport, data)
        other, mine = self.find_le_controller(to), [c.self_address for c in sender.le_connections.values() if c.peer_address == to]
        if other and mine:
            asyncio.get_running_loop().call_soon(other.on_link_acl_data, mine[0], transport, data)


class Chip(Controller):
    """Bumble's controller, with what a computer also asks of one: looking around for
    classic things, keys it has kept, and encryption."""
    here = True
    name_class = None  # (name, class of device), for what can be found

    def _status(self, command):
        self._send_hci_command_status(0, command.op_code)

    def on_hci_inquiry_command(self, command):
        self._status(command)
        for c in self.link.controllers:
            if c is not self and c.name_class and c.here:
                name, kind = c.name_class
                said = bytes([len(name) + 1, 9]) + name.encode() + bytes([5, 3, 0x0B, 0x11, 0x0E, 0x11])
                self.send_hci_packet(hci.HCI_Extended_Inquiry_Result_Event(
                    num_responses=1, bd_addr=c.public_address, page_scan_repetition_mode=1, reserved=0, class_of_device=kind,
                    clock_offset=0, rssi=-50, extended_inquiry_response=said.ljust(240, b"\0")))

        async def done():
            await asyncio.sleep(2)
            self.send_hci_packet(hci.HCI_Inquiry_Complete_Event(status=0))
        asyncio.ensure_future(done())

    def on_hci_create_connection_command(self, command):
        other = self.link.find_classic_controller(command.bd_addr)
        if other is None or not other.here:
            self._status(command)
            self.send_hci_packet(hci.HCI_Connection_Complete_Event(status=hci.HCI_ErrorCode.PAGE_TIMEOUT_ERROR, connection_handle=0, bd_addr=command.bd_addr,
                                                                   encryption_enabled=False, link_type=1))
            return
        super().on_hci_create_connection_command(command)

    def on_hci_authentication_requested_command(self, command):
        connection = self.find_classic_connection_by_handle(command.connection_handle)
        if not connection:
            return super().on_hci_authentication_requested_command(command)
        self._status(command)
        self.send_hci_packet(hci.HCI_Link_Key_Request_Event(bd_addr=connection.peer_address))

    def on_hci_set_connection_encryption_command(self, command):
        connection = self.find_classic_connection_by_handle(command.connection_handle)
        self._status(command)
        if connection:
            self.encrypted(connection)
            other = self.link.find_classic_controller(connection.peer_address)
            if other and (theirs := other.classic_connections.get(self.public_address)):
                other.encrypted(theirs)

    def encrypted(self, connection):
        self.send_hci_packet(hci.HCI_Encryption_Change_Event(status=0, connection_handle=connection.handle, encryption_enabled=1))

    def on_hci_read_encryption_key_size_command(self, command):
        return hci.HCI_Read_Encryption_Key_Size_ReturnParameters(status=0, connection_handle=command.connection_handle, key_size=16)

    def on_hci_read_voice_setting_command(self, command):
        return hci.HCI_Read_Voice_Setting_ReturnParameters(status=0, voice_setting=0x60)

    def on_hci_read_number_of_supported_iac_command(self, command):
        return hci.HCI_Read_Number_Of_Supported_IAC_ReturnParameters(status=0, num_support_iac=1)

    def on_hci_read_current_iac_lap_command(self, command):
        return hci.HCI_Read_Current_IAC_LAP_ReturnParameters(status=0, num_support_iac=1, iac_lap=bytes([0x33, 0x8B, 0x9E]))

    def on_hci_read_remote_version_information_command(self, command):
        self._status(command)
        self.send_hci_packet(hci.HCI_Read_Remote_Version_Information_Complete_Event(status=0, connection_handle=command.connection_handle, version=9, manufacturer_name=0xFFFF, subversion=0))

    def on_hci_command(self, command):
        if isinstance(command, hci.HCI_SyncCommand) and any(w in command.name for w in ("WRITE", "SET", "DELETE")):
            return hci.HCI_StatusReturnParameters(0)
        log(self.name, "was asked for something it doesn't know:", command.name)
        if isinstance(command, hci.HCI_SyncCommand):
            return super().on_hci_command(command)
        self._send_hci_command_status(hci.HCI_ErrorCode.UNKNOWN_HCI_COMMAND_ERROR, command.op_code)


class Yes(PairingDelegate):
    async def confirm(self, auto=False):
        return True

    async def compare_numbers(self, number, digits):
        return True


def thing(name, address, link):
    chip = Chip(name, link=link, public_address=address)
    device = Device(name=name, address=hci.Address(address), host=Host(chip, AsyncPipeSink(chip)))
    device.pairing_config_factory = lambda c: PairingConfig(sc=True, mitm=False, bonding=True, delegate=Yes(PairingDelegate.NO_OUTPUT_NO_INPUT),
                                                            identity_address_type=PairingConfig.AddressType.PUBLIC)
    device.on("connection", lambda c: (log(name, "connected"), c.on("pairing", lambda *_: log(name, "paired")), c.on("disconnection", lambda *_: log(name, "disconnected"))))
    return chip, device


async def keyboard(link):
    chip, device = thing("Desk Keyboard", KEYBOARD, link)
    device.le_enabled = True
    safe = Characteristic.READABLE | Characteristic.READ_REQUIRES_ENCRYPTION
    keys = Characteristic("2A4D", P.READ | P.NOTIFY, safe, bytes(8), [Descriptor("2908", READ, bytes([1, 1]))])
    device.add_services([
        Service("180A", [Characteristic("2A50", P.READ, READ, bytes([2, 0x6D, 4, 0x42, 0xB3, 1, 0]))]),
        Service("1812", [
            Characteristic("2A4E", P.READ | P.WRITE_WITHOUT_RESPONSE, READ | Characteristic.WRITEABLE, bytes([1])),
            Characteristic("2A4A", P.READ, safe, bytes([0x11, 1, 0, 3])),
            Characteristic("2A4C", P.WRITE_WITHOUT_RESPONSE, Characteristic.WRITEABLE, bytes([0])),
            Characteristic("2A4B", P.READ, safe, REPORT_MAP), keys]),
        Service("180F", [Characteristic("2A19", P.READ | P.NOTIFY, READ, bytes([64]))])])
    device.advertising_data = bytes(AdvertisingData([(AdvertisingData.FLAGS, bytes([6])), (AdvertisingData.COMPLETE_LOCAL_NAME, b"Desk Keyboard"),
                                                     (AdvertisingData.INCOMPLETE_LIST_OF_16_BIT_SERVICE_CLASS_UUIDS, bytes([0x12, 0x18])), (AdvertisingData.APPEARANCE, bytes([0xC1, 3]))]))
    await device.power_on()

    async def show():
        await device.start_advertising(auto_restart=True, own_address_type=hci.OwnAddressType.PUBLIC)

    async def press(c):
        code = {" ": 0x2C, "\n": 0x28, ";": 0x33, ".": 0x37, ">": 0x37, "-": 0x2D}.get(c) or (0x1E + (int(c) - 1) % 10 if c.isdigit() else 4 + ord(c.lower()) - 97)
        for report in (bytes([2 if c.isupper() or c == ">" else 0, 0, code, 0, 0, 0, 0, 0]), bytes(8)):
            keys.value = report
            await device.notify_subscribers(keys)
            await asyncio.sleep(0.02)
    await show()
    return chip, device, show, press


async def headphones(link):
    chip, device = thing("Everyday Headphones", HEADPHONES, link)
    chip.name_class = ("Everyday Headphones", 0x240404)
    device.classic_enabled = True
    device.sdp_service_records = {0x10001: make_audio_sink_service_sdp_records(0x10001)}
    await device.power_on()
    heard = [0]

    def packet(_):
        heard[0] += 1
        if heard[0] in (1, 50) or heard[0] % 500 == 0:
            log("headphones have heard", heard[0])

    def connected(server):
        log("headphones: the computer opened the way for music")
        f, m, b, s, a = Sbc.SamplingFrequency, Sbc.ChannelMode, Sbc.BlockLength, Sbc.Subbands, Sbc.AllocationMethod
        sink = server.add_sink(MediaCodecCapabilities(
            media_type=AVDTP_AUDIO_MEDIA_TYPE, media_codec_type=A2DP_SBC_CODEC_TYPE,
            media_codec_information=Sbc(sampling_frequency=f.SF_48000 | f.SF_44100, channel_mode=m.MONO | m.DUAL_CHANNEL | m.STEREO | m.JOINT_STEREO,
                                        block_length=b.BL_4 | b.BL_8 | b.BL_12 | b.BL_16, subbands=s.S_4 | s.S_8, allocation_method=a.LOUDNESS | a.SNR,
                                        minimum_bitpool_value=2, maximum_bitpool_value=53)))
        sink.on("rtp_packet", packet)
    listener = Listener.for_device(device)
    listener.on("connection", connected)
    await device.set_discoverable(True)
    await device.set_connectable(True)
    return chip, device


async def things(link):
    k_chip, k, show, press = await keyboard(link)
    h_chip, h = await headphones(link)
    log("the things are on")

    async def gone(device):
        for c in list(device.connections.values()):
            await c.disconnect()
    at = 0
    while True:
        await asyncio.sleep(0.3)
        lines = open(f"{ROOM}/do").read().split("\n")[:-1] if os.path.exists(f"{ROOM}/do") else []
        for line in lines[at:]:
            what, _, rest = line.partition(" ")
            try:
                if what == "type":
                    for c in rest.replace("\\n", "\n"):
                        await press(c)
                elif line == "keyboard off":
                    await k.stop_advertising()
                    await gone(k)
                elif line == "keyboard on":
                    await show()
                elif line == "headphones off":
                    h_chip.here = False
                    await gone(h)
                elif line == "headphones on":
                    h_chip.here = True
                log("did:", line)
            except Exception as e:
                log("could not:", line, repr(e))
        at = max(at, len(lines))


async def main():
    from bumble.transport import open_transport
    os.makedirs(ROOM, exist_ok=True)
    link = Air()
    vhci = await open_transport("vhci")
    Chip("computer", host_source=vhci.source, host_sink=vhci.sink, link=link, public_address=COMPUTER)
    await things(link)


if __name__ == "__main__":
    import logging
    logging.basicConfig(level=os.environ.get("BUMBLE", "WARNING"), stream=sys.stderr)
    asyncio.run(main())
