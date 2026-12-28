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
  "maintenance": {
    "maintenance-domain": [],
    "maintenance-actions": ["maintenance-domain"],
    "maintenance-store": ["maintenance-domain", "maintenance-actions"],
    "maintenance-chat": ["maintenance-domain", "maintenance-actions"],
    "maintenance-api": ["maintenance-domain", "maintenance-actions"],
    "maintenance-docker": ["maintenance-domain"],
    "maintenance": ["maintenance-domain", "maintenance-actions", "maintenance-store", "maintenance-chat", "maintenance-api", "maintenance-docker"]
  },
  "coordinator": {
    "coordinator": []
  },
  "scout": {
    "scout": []
  },
  "counterparties/amazon": {
    "amazon-domain": [],
    "amazon-actions": ["amazon-domain"],
    "amazon-site": ["amazon-domain", "amazon-actions"],
    "amazon-reader": ["amazon-domain", "amazon-actions"],
    "amazon-store": ["amazon-domain", "amazon-actions"],
    "amazon": ["amazon-domain", "amazon-actions", "amazon-site", "amazon-reader", "amazon-store"]
  },
  "counterparties/automall": {
    "automall-site": [],
    "automall": ["automall-site"]
  },
  "counterparties/cars24": {
    "cars24-site": [],
    "cars24": ["cars24-site"]
  },
  "counterparties/dubicars": {
    "dubicars-site": [],
    "dubicars": ["dubicars-site"]
  },
  "counterparties/yallamotor": {
    "yallamotor-site": [],
    "yallamotor": ["yallamotor-site"]
  },
  "counterparties/carswitch": {
    "carswitch-domain": [],
    "carswitch-actions": ["carswitch-domain"],
    "carswitch-site": ["carswitch-domain", "carswitch-actions"],
    "carswitch": ["carswitch-domain", "carswitch-actions", "carswitch-site"]
  },
  "counterparties/dubizzle": {
    "dubizzle-domain": [],
    "dubizzle-json": ["dubizzle-domain"],
    "dubizzle-actions": ["dubizzle-domain"],
    "dubizzle-site": ["dubizzle-domain", "dubizzle-actions"],
    "dubizzle-reader": ["dubizzle-domain", "dubizzle-json", "dubizzle-actions"],
    "dubizzle-store": ["dubizzle-domain", "dubizzle-json", "dubizzle-actions"],
    "dubizzle": ["dubizzle-domain", "dubizzle-actions", "dubizzle-site", "dubizzle-reader", "dubizzle-store"]
  },
  "counterparties/noon": {
    "noon-domain": [],
    "noon-actions": ["noon-domain"],
    "noon-site": ["noon-domain", "noon-actions"],
    "noon-reader": ["noon-domain", "noon-actions"],
    "noon-store": ["noon-domain", "noon-actions"],
    "noon": ["noon-domain", "noon-actions", "noon-site", "noon-reader", "noon-store"]
  },
  "counterparties/openweb": {
    "openweb-domain": [],
    "openweb-actions": ["openweb-domain"],
    "openweb-researcher": ["openweb-domain", "openweb-actions"],
    "openweb": ["openweb-domain", "openweb-actions", "openweb-researcher"]
  },
  "counterparties/researcher": {
    "researcher-domain": [],
    "researcher-actions": ["researcher-domain"],
    "researcher-model": ["researcher-domain", "researcher-actions"],
    "researcher": ["researcher-domain", "researcher-actions", "researcher-model"]
  },
  "counterparties/telegram": {
    "telegram-domain": [],
    "telegram-actions": ["telegram-domain"],
    "telegram-account": ["telegram-domain", "telegram-actions"],
    "telegram-reader": ["telegram-domain", "telegram-actions"],
    "telegram-store": ["telegram-domain", "telegram-actions"],
    "telegram": ["telegram-domain", "telegram-actions", "telegram-account", "telegram-reader", "telegram-store"]
  },
  "counterparties/shopper": {
    "shopper-domain": [],
    "shopper-actions": ["shopper-domain"],
    "shopper-store": ["shopper-domain", "shopper-actions"],
    "shopper-chat": ["shopper-domain", "shopper-actions"],
    "shopper-agent": ["shopper-domain", "shopper-actions"],
    "shopper-models": ["shopper-domain", "shopper-actions"],
    "shopper": ["shopper-domain", "shopper-actions", "shopper-store", "shopper-chat", "shopper-agent", "shopper-models"]
  },
  "counterparties/reddit": {
    "reddit-domain": [],
    "reddit-actions": ["reddit-domain"],
    "reddit-archives": ["reddit-domain", "reddit-actions"],
    "reddit-model": ["reddit-domain", "reddit-actions"],
    "reddit": ["reddit-domain", "reddit-actions", "reddit-archives", "reddit-model"]
  },
  "counterparties/youtube": {
    "youtube-domain": [],
    "youtube-actions": ["youtube-domain"],
    "youtube-ytdlp": ["youtube-domain", "youtube-actions"],
    "youtube-model": ["youtube-domain", "youtube-actions"],
    "youtube": ["youtube-domain", "youtube-actions", "youtube-ytdlp", "youtube-model"]
  },
  "domains": ["broker-domain", "maintenance-domain", "amazon-domain", "carswitch-domain", "dubizzle-domain", "noon-domain", "openweb-domain", "researcher-domain", "telegram-domain", "shopper-domain", "reddit-domain", "youtube-domain"],
  "pure": ["counterparty-domain", "thiserror", "time", "unicode-normalization", "used-cars-domain", "uuid"]
}'

violations=$(cargo metadata --format-version 1 --no-deps --locked | jq -r --argjson rules "$rules" '
  .workspace_root as $root
  | def part: ltrimstr($root) | split("/") | if .[1] == "counterparties" then .[1:3] | join("/") else .[1] end;
  ([.packages[] | {key: .name, value: (.manifest_path | part)}] | from_entries) as $parts
  | .packages[] as $package
  | ($package.manifest_path | part) as $part
  | (
      ( $package.dependencies[]
        | select(.path != null)
        | select($parts[.name] != $part)
        | select($parts[.name] | startswith("libs") | not)
        | "\($package.name) in \($part)/ depends on \(.name) in \($parts[.name])/ (\(.kind // "normal")), but parts talk to each other over HTTP only" ),
      ( $rules[$part][$package.name] as $allowed
        | if $allowed != null then
            ( $package.dependencies[]
              | select(.name as $name | $rules[$part] | has($name))
              | select(.name as $name | $allowed | index($name) | not)
              | "\($package.name) depends on \(.name), but may depend only on: \(if $allowed == [] then "none of ours" else $allowed | join(", ") end)" ),
            ( if $rules.domains | index($package.name) then
                $package.dependencies[]
                | select(.name as $name | $rules[$part] | has($name) | not)
                | select(.name as $name | $rules.pure | index($name) | not)
                | "\($package.name) depends on \(.name) (\(.kind // "normal")), but may use only pure crates: \($rules.pure | join(", "))"
              else empty end )
          elif $rules[$part] != null then
            "\($package.name) lives in \($part)/ but is missing from the rules in scripts/check-architecture.sh"
          else empty end )
    )
')

if [ -n "$violations" ]; then
  echo "$violations"
  exit 1
fi

echo "architecture: every dependency points the right way"
