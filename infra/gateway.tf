# The gateway, which carries public HTTPS to hubs without decrypting it, on its own machine, as gateway/README.md says.
# The machine is set up at its first boot, the only time it reads any of this, so a change to it replaces the machine.

locals {
  # The domain hubs' public names are under. Hubs can serve anything, so it isn't the site's: a block on it leaves the
  # site, the relay and app updates alone.
  public_domain = "roundhouse.systems"

  gateway_hostname = "gateway.${local.public_domain}"

  # Hubs are reached through this relay, so the gateway runs in the same region.
  gateway_relay = "usw1"

  gateway_unit = replace(
    replace(file("${path.module}/gateway/gateway.container"), "@DOMAIN@", local.public_domain),
    "@RELAY@", "https://${local.gateway_relay}.${local.relay_domain}",
  )

  # Each file on the machine. When the OS updates, and its network, are the relay's.
  gateway_files = {
    "/etc/containers/systemd/gateway.container"      = { mode = 420, contents = local.gateway_unit }
    "/etc/systemd/journald.conf.d/keep-a-week.conf"  = { mode = 420, contents = file("${path.module}/gateway/journald.conf") }
    "/etc/zincati/config.d/55-updates-strategy.toml" = { mode = 420, contents = file("${path.module}/relay/updates.toml") }
    # NetworkManager reads only a connection no one else can.
    "/etc/NetworkManager/system-connections/wired.nmconnection" = { mode = 384, contents = file("${path.module}/relay/wired.nmconnection") }
  }

  # What the machine is given at its first boot, as Ignition.
  gateway_boot = jsonencode({
    ignition = { version = "3.4.0" }
    storage = {
      files = [for path, file in local.gateway_files : {
        path     = path
        mode     = file.mode
        contents = { source = "data:;base64,${base64encode(file.contents)}" }
      }]
    }
    systemd = {
      units = [{
        name    = "podman-auto-update.timer"
        enabled = true
        # The timer runs daily unless told otherwise.
        dropins = [{ name = "hourly.conf", contents = "[Timer]\nOnCalendar=hourly\n" }]
      }]
    }
  })
}

resource "vultr_firewall_group" "gateway" {
  description = "The gateway's port"
}

resource "vultr_firewall_rule" "gateway" {
  for_each = local.every_address

  firewall_group_id = vultr_firewall_group.gateway.id
  protocol          = "tcp"
  port              = "443"
  ip_type           = each.key
  subnet            = each.value.subnet
  subnet_size       = each.value.size
}

# Stands for what the machine reads at boot, so a change to it replaces the machine.
resource "terraform_data" "gateway_boot" {
  input = sha256(local.gateway_boot)
}

resource "vultr_instance" "gateway" {
  label    = local.gateway_hostname
  hostname = local.gateway_hostname
  region   = local.relays[local.gateway_relay].region
  # The relay's plan and OS, as relay.tf says.
  plan              = "vhp-1c-1gb-amd"
  os_id             = 391
  enable_ipv6       = true
  firewall_group_id = vultr_firewall_group.gateway.id
  backups           = "disabled"
  activation_email  = false
  user_data         = local.gateway_boot

  lifecycle {
    replace_triggered_by = [terraform_data.gateway_boot]
  }
}

# The domain's nameservers are this zone's, set by hand where it's registered.
resource "aws_route53_zone" "public" {
  name = local.public_domain

  # Deleting it would take every hub's public name with it, and a new zone gets other nameservers.
  lifecycle {
    prevent_destroy = true
  }
}

# A resolver remembers that a name isn't there for as long as this record's TTL, which Route 53 makes 15 minutes. So an
# address someone tried before it was turned on would seem broken for that long after.
resource "aws_route53_record" "public_soa" {
  zone_id         = aws_route53_zone.public.zone_id
  name            = local.public_domain
  type            = "SOA"
  ttl             = 60
  records         = ["${aws_route53_zone.public.primary_name_server}. awsdns-hostmaster.amazon.com. 1 7200 900 1209600 60"]
  allow_overwrite = true
}

# Hubs' names point at this one rather than at the machine's addresses, so replacing the machine changes only these.
resource "aws_route53_record" "gateway_a" {
  zone_id = aws_route53_zone.public.zone_id
  name    = local.gateway_hostname
  type    = "A"
  ttl     = 60
  records = [vultr_instance.gateway.main_ip]
}

resource "aws_route53_record" "gateway_aaaa" {
  zone_id = aws_route53_zone.public.zone_id
  name    = local.gateway_hostname
  type    = "AAAA"
  ttl     = 60
  records = [vultr_instance.gateway.v6_main_ip]
}

# Whether the gateway accepts connections, which Route 53 tries from several places every 30 seconds. It holds no
# certificate, so it can't answer more than that.
resource "aws_route53_health_check" "gateway" {
  fqdn              = local.gateway_hostname
  type              = "TCP"
  port              = 443
  request_interval  = 30
  failure_threshold = 3

  tags = { Name = local.gateway_hostname }
}

# Emails as relay.tf's alarm does.
resource "aws_cloudwatch_metric_alarm" "gateway_down" {
  provider = aws.us_east_1

  alarm_name          = "${local.gateway_hostname} is down"
  alarm_description   = "Route 53 can't connect to ${local.gateway_hostname} on port 443, as infra/gateway/README.md says"
  namespace           = "AWS/Route53"
  metric_name         = "HealthCheckStatus"
  dimensions          = { HealthCheckId = aws_route53_health_check.gateway.id }
  statistic           = "Minimum"
  period              = 60
  evaluation_periods  = 2
  comparison_operator = "LessThanThreshold"
  threshold           = 1
  treat_missing_data  = "breaching"
  alarm_actions       = [aws_sns_topic.alerts.arn]
  ok_actions          = [aws_sns_topic.alerts.arn]
}

output "public_nameservers" {
  description = "The nameservers to set where the domain of hubs' public names is registered"
  value       = aws_route53_zone.public.name_servers
}
