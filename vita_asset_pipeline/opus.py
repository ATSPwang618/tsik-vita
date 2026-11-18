"""Read Nintendo Opus and remux it into Ogg without re-encoding."""
import struct


def opus_samples(packet: bytes) -> int:
    toc = packet[0]
    config, code = toc >> 3, toc & 3
    per_frame = (480, 960, 1920, 2880)[config & 3] if config < 12 else ((480 << (config & 1)) if config < 16 else (120 << (config & 3)))
    count = 1 if code == 0 else 2 if code < 3 else packet[1] & 63
    assert 0 < count * per_frame <= 5760
    return count * per_frame


def nopus_packets(data: bytes) -> tuple[int, int, list[bytes]]:
    assert struct.unpack_from('<I', data)[0] == 0x80000001 and len(data) >= 32
    channels = data[9]
    rate, offset = struct.unpack_from('<II', data, 12)
    preskip = struct.unpack_from('<I', data, 28)[0]
    assert rate == 48000 and channels in (1, 2) and preskip <= 65535
    assert struct.unpack_from('<I', data, offset)[0] == 0x80000004
    end = offset + 8 + struct.unpack_from('<I', data, offset + 4)[0]
    assert end <= len(data)
    position, packets = offset + 8, []
    while position < end:
        size = struct.unpack_from('>I', data, position)[0]
        position += 8
        packet = data[position:position + size]
        assert len(packet) == size and size > 0 and position + size <= end
        opus_samples(packet)
        packets.append(packet)
        position += size
    assert position == end and packets
    return channels, preskip, packets


def _crc_table() -> tuple[int, ...]:
    table = []
    for byte in range(256):
        value = byte << 24
        for _ in range(8):
            value = ((value << 1) ^ (0x04c11db7 if value & 0x80000000 else 0)) & 0xffffffff
        table.append(value)
    return tuple(table)


CRC_TABLE = _crc_table()


def ogg_crc(data: bytes) -> int:
    value = 0
    for byte in data:
        value = ((value << 8) & 0xffffffff) ^ CRC_TABLE[(value >> 24) ^ byte]
    return value


def nopus_to_ogg(data: bytes) -> tuple[bytes, int, int]:
    """Losslessly remux Nintendo Opus packets, retaining the exact decoded sample count."""
    channels, preskip, packets = nopus_packets(data)
    output, sequence, granule = bytearray(), 0, 0

    def page(content: bytes, gp: int, flags: int = 0) -> None:
        nonlocal sequence
        lacing = bytes([255] * (len(content) // 255) + [len(content) % 255])
        assert len(lacing) <= 255
        header = struct.pack('<4sBBQIIIB', b'OggS', 0, flags, gp, 0x4b4e4946, sequence, 0, len(lacing))
        record = bytearray(header + lacing + content)
        struct.pack_into('<I', record, 22, ogg_crc(record))
        output.extend(record)
        sequence += 1

    page(struct.pack('<8sBBHIhB', b'OpusHead', 1, channels, preskip, 48000, 0, 0), 0, 2)
    vendor = b'knife compact offline converter'
    page(b'OpusTags' + struct.pack('<I', len(vendor)) + vendor + struct.pack('<I', 0), 0)
    for k, packet in enumerate(packets):
        granule += opus_samples(packet)
        page(packet, granule, 4 if k == len(packets) - 1 else 0)
    return bytes(output), channels, granule - preskip
