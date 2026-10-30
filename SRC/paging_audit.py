#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""Assert that a paged read of the Query API returns the same total at every page size.

    python3 "PODS/POD.protocols/PROTOCOL.discovery.NMOS/SRC/paging_audit.py"
    python3 "PODS/POD.protocols/PROTOCOL.discovery.NMOS/SRC/paging_audit.py" --query http://host:3211/x-nmos/query/v1.3

Exits 1 naming the resource and the page sizes that disagreed.
"""
import argparse
import json
import sys
import urllib.error
import urllib.request

DEFAULT_QUERY = "http://localhost:3211/x-nmos/query/v1.3"
RESOURCES = ("nodes", "devices", "senders", "receivers", "flows", "sources")
LIMITS = (100, 10, 5, 3)

# THE DEFECT THIS ASSERTS AGAINST, and why a single read cannot find it.
#
# The Query API pages, announces the page size only in `X-Paging-Limit` and the
# `Link` header, and publishes NO TOTAL COUNT ANYWHERE. So a reader that trusts
# one response gets a clean 200 and a plausible number that is wrong, with
# nothing in the payload to say so.
#
# `rel="prev"` IS THE TRAVERSAL AND `rel="next"` IS NOT. The default
# `paging.order=update` returns the collection newest-first, so `prev` walks
# toward older entries -- deeper into the set -- while `next` walks toward
# entries that do not exist yet. On a registry nobody is writing to, `next`
# returns an empty page on the first hop. Measured 2026-09-05 over 55 senders:
#
#     following next   limit 100 -> 55    limit 10 -> 10    limit 5 -> 5
#     following prev   limit 100 -> 55    limit 10 -> 55    limit 5 -> 55
#
# Three of those `next` numbers are wrong and all six requests returned 200.
# THE INVARIANCE IS THE ONLY AVAILABLE PROOF: with no total to compare against,
# "the same answer at four page sizes" is what stands in for one, which is why
# this is a script that can be re-run rather than a number written in a comment.


def links(headers):
    out = {}
    for part in headers.get("Link", "").split(","):
        if "<" in part and 'rel="' in part:
            out[part.split('rel="')[1].split('"')[0]] = part[part.index("<") + 1:part.index(">")]
    return out


def collect(query, resource, limit):
    """Ids of every entry, and the number of pages it took to see them all."""
    url = "%s/%s?paging.limit=%d" % (query.rstrip("/"), resource, limit)
    ids, pages, seen = set(), 0, set()
    while url and url not in seen and pages < 2000:
        seen.add(url)
        with urllib.request.urlopen(url, timeout=5) as response:
            page = json.loads(response.read().decode("utf8"))
            headers = response.headers
        pages += 1
        if not page:
            break
        # Ids, not a running length: the first page of a `prev` walk and the
        # unpaged default response are the same page, so summing lengths would
        # count it twice.
        ids.update(entry.get("id") for entry in page)
        url = links(headers).get("prev")
    return ids, pages


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--query", default=DEFAULT_QUERY)
    args = parser.parse_args()

    failed = False
    for resource in RESOURCES:
        results = {}
        for limit in LIMITS:
            try:
                ids, pages = collect(args.query, resource, limit)
            except urllib.error.HTTPError as exc:
                if exc.code == 404:
                    print("    %-10s not published by this registry" % resource)
                    break
                print("    %-10s HTTP %s at limit %d" % (resource, exc.code, limit))
                failed = True
                break
            except (urllib.error.URLError, OSError, ValueError) as exc:
                print("    %s did not answer — %s" % (args.query, exc))
                return 1
            results[limit] = (ids, pages)
        else:
            totals = {limit: len(ids) for limit, (ids, _) in results.items()}
            spread = "  ".join("limit %d → %d in %dp" % (limit, len(ids), pages)
                               for limit, (ids, pages) in results.items())
            if len(set(totals.values())) == 1:
                print("    %-10s %d, stable   %s" % (resource, next(iter(totals.values())), spread))
            else:
                failed = True
                print("    %-10s DISAGREES  %s" % (resource, spread))
                # Which entries a page size missed is the actionable half: a
                # count that differs says paging is wrong, and the difference
                # says where the walk stopped.
                widest = max(results, key=lambda k: len(results[k][0]))
                for limit, (ids, _) in results.items():
                    missing = results[widest][0] - ids
                    if missing:
                        print("               limit %d missed %d: %s" % (
                            limit, len(missing),
                            ", ".join(sorted(str(i)[:8] for i in missing)[:5])))
    if failed:
        print("    A paged read that depends on the page size is a wrong number")
        print("    wearing a 200. Follow `Link rel=\"prev\"` until a page is empty.")
        return 1
    print("    Every resource returns the same total at every page size.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
