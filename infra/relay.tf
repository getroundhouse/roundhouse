# The relay Roundhouse runs, upstream's `iroh-relay`, on a machine of its own in each region, as relay/README.md says.
# Each machine is set up at its first boot from relay/, and a change to anything there replaces the machine, since that
# boot is the only time it reads them. Its IPv4 address is reserved apart from the machine, so a replacement keeps it,
# and its hostname's records are in dns.tf's zone.

locals {
  # Each region's relay, by the name its hostname starts with: a region code of our own, so the name outlives a move
  # between hosts.
  relays = {
    usw1 = { region = "sea" }
  }

  relay_domain = "relay.getroundhouse.dev"

  # The ports relay/README.md lists, open to every address.
  relay_ports = {
    http  = { protocol = "tcp", port = "80" }
    https = { protocol = "tcp", port = "443" }
    quic  = { protocol = "udp", port = "7842" }
  }
  relay_sources = {
    v4 = { subnet = "0.0.0.0", size = 0 }
    v6 = { subnet = "::", size = 0 }
  }

  # The relay's settings, with its hostname, and the address alerts go to, which Let's Encrypt writes to about the
  # certificate.
  relay_settings = {
    for name, relay in local.relays : name => replace(
      replace(file("${path.module}/relay/iroh-relay.toml"), "@HOSTNAME@", "${name}.${local.relay_domain}"),
      "@CONTACT@", local.secrets["alert_email"],
    )
  }

  # Where each of relay/'s files goes on a machine, and its mode.
  relay_files = {
    "iroh-relay.container" = { path = "/etc/containers/systemd/iroh-relay.container", mode = 420 }
    "updates.toml"         = { path = "/etc/zincati/config.d/55-updates-strategy.toml", mode = 420 }
    # NetworkManager reads only a connection no one else can.
    "wired.nmconnection" = { path = "/etc/NetworkManager/system-connections/wired.nmconnection", mode = 384 }
  }

  # What each machine is given at its first boot, as Ignition: the relay's settings and unit, when the OS updates, and
  # its network. Its hostname is the instance's, which the host sets, since the image already has /etc/hostname, and
  # Ignition stops the boot rather than overwrite a file it didn't make.
  relay_boot = {
    for name, relay in local.relays : name => jsonencode({
      ignition = { version = "3.4.0" }
      storage = {
        directories = [{ path = "/var/lib/iroh-relay", mode = 448 }]
        files = concat(
          [{
            path     = "/etc/iroh-relay/iroh-relay.toml"
            mode     = 420
            contents = { source = "data:;base64,${base64encode(local.relay_settings[name])}" }
          }],
          [for file, at in local.relay_files : {
            path     = at.path
            mode     = at.mode
            contents = { source = "data:;base64,${filebase64("${path.module}/relay/${file}")}" }
          }],
        )
      }
      systemd = {
        units = [{
          name     = "update-on-first-boot.service"
          enabled  = true
          contents = file("${path.module}/relay/update-on-first-boot.service")
        }]
      }
    })
  }
}

resource "vultr_reserved_ip" "relay" {
  for_each = local.relays

  label   = "${each.key}.${local.relay_domain}"
  region  = each.value.region
  ip_type = "v4"
}

resource "vultr_firewall_group" "relay" {
  description = "The relay's ports"
}

resource "vultr_firewall_rule" "relay" {
  for_each = {
    for pair in setproduct(keys(local.relay_ports), keys(local.relay_sources)) : "${pair[0]}-${pair[1]}" => {
      port   = local.relay_ports[pair[0]]
      source = local.relay_sources[pair[1]]
      type   = pair[1]
    }
  }

  firewall_group_id = vultr_firewall_group.relay.id
  protocol          = each.value.port.protocol
  port              = each.value.port.port
  ip_type           = each.value.type
  subnet            = each.value.source.subnet
  subnet_size       = each.value.source.size
}

# Stands for what a machine reads at boot, so a change to it replaces the machine.
resource "terraform_data" "relay_boot" {
  for_each = local.relays

  input = sha256(local.relay_boot[each.key])
}

resource "vultr_instance" "relay" {
  for_each = local.relays

  label    = "${each.key}.${local.relay_domain}"
  hostname = "${each.key}.${local.relay_domain}"
  region   = each.value.region
  # 1 shared vCPU, 1 GB and 2 TB of traffic a month, on AMD.
  plan = "vhp-1c-1gb-amd"
  # Fedora CoreOS, from its stable stream, which updates itself as updates.toml says.
  os_id             = 391
  enable_ipv6       = true
  reserved_ip_id    = vultr_reserved_ip.relay[each.key].id
  firewall_group_id = vultr_firewall_group.relay.id
  backups           = "disabled"
  activation_email  = false
  user_data         = local.relay_boot[each.key]

  lifecycle {
    replace_triggered_by = [terraform_data.relay_boot[each.key]]
  }
}

# Each relay's hostname. Its IPv4 address is the reserved one, made before the machine, so the A record is there when
# the machine first asks Let's Encrypt for its certificate, and a replacement keeps it. The IPv6 address is the
# machine's, so a replacement changes the AAAA record just after it's made, and the relay asks again until Let's
# Encrypt can reach it.
resource "aws_route53_record" "relay_a" {
  for_each = local.relays

  zone_id = aws_route53_zone.getroundhouse.zone_id
  name    = "${each.key}.${local.relay_domain}"
  type    = "A"
  ttl     = 300
  records = [vultr_reserved_ip.relay[each.key].subnet]
}

resource "aws_route53_record" "relay_aaaa" {
  for_each = local.relays

  zone_id = aws_route53_zone.getroundhouse.zone_id
  name    = "${each.key}.${local.relay_domain}"
  type    = "AAAA"
  ttl     = 300
  records = [vultr_instance.relay[each.key].v6_main_ip]
}

# Whether each relay answers over HTTPS, which Route 53 asks from several places every 30 seconds, at the hostname's
# IPv4 address, and calls down after three failures in a row.
resource "aws_route53_health_check" "relay" {
  for_each = local.relays

  fqdn              = "${each.key}.${local.relay_domain}"
  type              = "HTTPS"
  port              = 443
  resource_path     = "/ping"
  enable_sni        = true
  request_interval  = 30
  failure_threshold = 3

  tags = { Name = "${each.key}.${local.relay_domain}" }
}

# Emails alerts.tf's topic when a relay's health check has been down for two minutes, and again when it's back. No
# data counts as down, so a check that stops reporting isn't taken for a relay that's up.
resource "aws_cloudwatch_metric_alarm" "relay_down" {
  for_each = local.relays
  provider = aws.us_east_1

  alarm_name          = "${each.key}.${local.relay_domain} is down"
  alarm_description   = "Route 53 can't reach https://${each.key}.${local.relay_domain}/ping, as infra/relay/README.md says"
  namespace           = "AWS/Route53"
  metric_name         = "HealthCheckStatus"
  dimensions          = { HealthCheckId = aws_route53_health_check.relay[each.key].id }
  statistic           = "Minimum"
  period              = 60
  evaluation_periods  = 2
  comparison_operator = "LessThanThreshold"
  threshold           = 1
  treat_missing_data  = "breaching"
  alarm_actions       = [aws_sns_topic.alerts.arn]
  ok_actions          = [aws_sns_topic.alerts.arn]
}
