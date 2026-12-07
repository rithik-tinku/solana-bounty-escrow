import asyncio
import base64
import hashlib
import json
import os
import struct
from datetime import datetime, timezone
from typing import Any, Dict, Optional

from solders.pubkey import Pubkey
from solders.rpc.config import RpcTransactionLogsFilterMentions
from solana.rpc.websocket_api import connect

DEFAULT_PROGRAM_ID = "E3Ahwwp1HuMZgFmgZHBT75kzfeKqD35E65VqpAmTmbnw"
DEVNET_WS_URL = os.getenv("SOLANA_WS_URL", "wss://api.devnet.solana.com")
PROGRAM_ID = os.getenv("BOUNTY_PROGRAM_ID", DEFAULT_PROGRAM_ID)


def event_discriminator(name: str) -> bytes:
    return hashlib.sha256(f"event:{name}".encode("utf-8")).digest()[:8]


DISC_BOUNTY_CREATED = event_discriminator("BountyCreated")
DISC_WORK_SUBMITTED = event_discriminator("WorkSubmitted")
DISC_BOUNTY_PAID = event_discriminator("BountyPaid")


def _read_pubkey(data: bytes, offset: int) -> tuple[str, int]:
    return str(Pubkey.from_bytes(data[offset : offset + 32])), offset + 32


def _read_u64(data: bytes, offset: int) -> tuple[int, int]:
    val = struct.unpack_from("<Q", data, offset)[0]
    return val, offset + 8


def _read_string(data: bytes, offset: int) -> tuple[str, int]:
    length = struct.unpack_from("<I", data, offset)[0]
    offset += 4
    val = data[offset : offset + length].decode("utf-8", errors="replace")
    return val, offset + length


def decode_anchor_event(raw: bytes) -> Optional[Dict[str, Any]]:
    if len(raw) < 8:
        return None
    disc, body = raw[:8], raw[8:]

    if disc == DISC_BOUNTY_CREATED:
        bounty, off = _read_pubkey(body, 0)
        sponsor, off = _read_pubkey(body, off)
        bounty_id, off = _read_u64(body, off)
        title, off = _read_string(body, off)
        reward_lamports, _ = _read_u64(body, off)
        return {
            "event": "BountyCreated",
            "bounty": bounty,
            "sponsor": sponsor,
            "bounty_id": bounty_id,
            "title": title,
            "reward_lamports": reward_lamports,
        }

    if disc == DISC_WORK_SUBMITTED:
        bounty, off = _read_pubkey(body, 0)
        builder, off = _read_pubkey(body, off)
        submission_url, _ = _read_string(body, off)
        return {
            "event": "WorkSubmitted",
            "bounty": bounty,
            "builder": builder,
            "submission_url": submission_url,
        }

    if disc == DISC_BOUNTY_PAID:
        bounty, off = _read_pubkey(body, 0)
        sponsor, off = _read_pubkey(body, off)
        builder, off = _read_pubkey(body, off)
        reward_lamports, _ = _read_u64(body, off)
        return {
            "event": "BountyPaid",
            "bounty": bounty,
            "sponsor": sponsor,
            "builder": builder,
            "reward_lamports": reward_lamports,
        }

    return None


async def watch_bounties() -> None:
    program_pubkey = Pubkey.from_string(PROGRAM_ID)
    print(
        json.dumps(
            {
                "status": "connecting",
                "ws_url": DEVNET_WS_URL,
                "program_id": PROGRAM_ID,
                "timestamp": datetime.now(timezone.utc).isoformat(),
            }
        ),
        flush=True,
    )

    async with connect(DEVNET_WS_URL) as websocket:
        await websocket.logs_subscribe(
            filter_=RpcTransactionLogsFilterMentions(program_pubkey)
        )
        first_resp = await websocket.recv()
        print(
            json.dumps(
                {
                    "status": "subscribed",
                    "subscription_id": getattr(first_resp[0], "result", None),
                    "timestamp": datetime.now(timezone.utc).isoformat(),
                }
            ),
            flush=True,
        )

        async for msg in websocket:
            for item in msg:
                result = getattr(item, "result", None)
                if result is None:
                    continue
                value = getattr(result, "value", None)
                if value is None or getattr(value, "err", None) is not None:
                    continue

                signature = str(getattr(value, "signature", ""))
                logs = getattr(value, "logs", []) or []

                for line in logs:
                    if not line.startswith("Program data: "):
                        continue
                    b64_payload = line.removeprefix("Program data: ").strip()
                    try:
                        raw = base64.b64decode(b64_payload)
                        decoded = decode_anchor_event(raw)
                    except Exception:
                        continue

                    if decoded is not None:
                        decoded["signature"] = signature
                        decoded["timestamp"] = datetime.now(timezone.utc).isoformat()
                        print(json.dumps(decoded), flush=True)


if __name__ == "__main__":
    try:
        asyncio.run(watch_bounties())
    except KeyboardInterrupt:
        pass
