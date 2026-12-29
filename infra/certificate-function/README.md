# Certificate function

The AWS Lambda hubs call to turn their public addresses on and off, at `https://link.getroundhouse.dev/v1/address`. It runs [`apps/certificate-function`](../../apps/certificate-function/), which sets the DNS records that lead to a hub and gets the hub's certificate from Let's Encrypt. [`../certificate-function.tf`](../certificate-function.tf) defines it and everything around it, and [`../gateway/README.md`](../gateway/README.md) describes the gateway its records lead to.

If it's down, hubs whose addresses are on keep working. Only new hubs, renewals and new iroh keys wait.

## Deploying a version

A person applies each version, since the function can point any hub's name elsewhere and get a certificate for it.

1. **Build and upload it** from `main`, with an AWS profile for the account. This needs what building Roundhouse needs, and prints the version:

   ```sh
   infra/certificate-function/build.sh
   ```

2. **Set `certificate_function_version`** in `../certificate-function.tf` to that version, in a PR.
3. **Apply `infra/`** once it merges, as [`../README.md`](../README.md) says.

To undo one, set the version before it and apply. The bucket keeps every build.

## Blocking a hub

Set `blocked` on the hub's item, so the function refuses to turn its address on again:

```sh
aws dynamodb update-item --region us-west-2 --table-name hubs --key '{"id": {"S": "hub#HUB"}}' \
  --update-expression 'SET blocked = :yes' --expression-attribute-values '{":yes": {"BOOL": true}}'
```

Then delete the hub's records, so the gateway stops finding it within a minute:

```sh
zone="$(aws route53 list-hosted-zones-by-name --dns-name roundhouse.systems --query 'HostedZones[0].Id' --output text)"
aws route53 list-resource-record-sets --hosted-zone-id "$zone" --start-record-name HUB.roundhouse.systems \
  --query "ResourceRecordSets[?ends_with(Name, 'HUB.roundhouse.systems.')]" |
  jq '{Changes: map({Action: "DELETE", ResourceRecordSet: .})}' > changes.json
aws route53 change-resource-record-sets --hosted-zone-id "$zone" --change-batch file://changes.json
```

## Certificates

Let's Encrypt gives the domain 50 new certificates in 7 days, not counting renewals. After that it refuses, and new hubs can't turn their addresses on until some of the 7 days have passed. Each new hub takes one, and an alarm emails the address alerts go to once 30 have asked in 7 days. If one network or a few hubs are using them up, their addresses and names are in the logs.

The domain's CAA records allow only this function's Let's Encrypt account to get certificates, and only by changing DNS. Terraform makes the account and keeps its key in the state. Replacing the account replaces the CAA records with it.

## Logs

Each signed request leaves a line with the time, the client's IP address and the hub. New hubs, orders, certificates and failures have lines too, without the address. People are told that's all it keeps, and only for 7 days, so CloudWatch deletes them after that. The table keeps a network's count of new hubs for two days.

A second alarm goes off when 5 requests fail in an hour. The reasons are the lines whose `event` is `certificate_function.failed`.
