#!/usr/bin/env bash
# Fails when a crate depends on something its place in the repository forbids.
set -euo pipefail

rules='{
  "broker": {
    "broker-domain": [],
    "broker-actions": ["broker-domain"],
    "broker-store": ["broker-domain", "broker-actions"],
    "broker-files": ["broker-domain", "broker-actions"],
    "broker-api": ["broker-domain", "broker-actions"],
    "broker": ["broker-domain", "broker-actions", "broker-store", "broker-files", "broker-api"]
  },
  "pure": ["thiserror", "time", "unicode-normalization", "uuid"]
}'

violations=$(cargo metadata --format-version 1 --no-deps --locked | jq -r --argjson rules "$rules" '
  .workspace_root as $root
  | def part: ltrimstr($root) | split("/") | if .[1] == "finders" or .[1] == "seekers" then .[1:3] | join("/") else .[1] end;
  ([.packages[] | {key: .name, value: (.manifest_path | part)}] | from_entries) as $parts
  | .packages[] as $package
  | ($package.manifest_path | part) as $part
  | (
      ( $package.dependencies[]
        | select(.path != null)
        | select($parts[.name] != $part)
        | "\($package.name) in \($part)/ depends on \(.name) in \($parts[.name])/ (\(.kind // "normal")), but parts talk to each other over HTTP only" ),
      ( $rules.broker[$package.name] as $allowed
        | if $allowed != null then
            ( $package.dependencies[]
              | select(.name as $name | $rules.broker | has($name))
              | select(.name as $name | $allowed | index($name) | not)
              | "\($package.name) depends on \(.name), but may depend only on: \(if $allowed == [] then "none of ours" else $allowed | join(", ") end)" ),
            ( if $package.name == "broker-domain" then
                $package.dependencies[]
                | select(.name as $name | $rules.broker | has($name) | not)
                | select(.name as $name | $rules.pure | index($name) | not)
                | "broker-domain depends on \(.name) (\(.kind // "normal")), but may use only pure crates: \($rules.pure | join(", "))"
              else empty end )
          elif $part == "broker" then
            "\($package.name) lives in broker/ but is missing from the rules in scripts/check-architecture.sh"
          else empty end )
    )
')

if [ -n "$violations" ]; then
  echo "$violations"
  exit 1
fi

echo "architecture: every dependency points the right way"
