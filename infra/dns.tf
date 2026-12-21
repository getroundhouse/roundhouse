# getroundhouse.dev's DNS. The domain's nameservers are this zone's, set by hand where the domain is registered, so
# every record of the domain is here: the site's, the relay's in relay.tf and the CDN's in releases.tf.
resource "aws_route53_zone" "getroundhouse" {
  name = "getroundhouse.dev"

  # Deleting it would take the site and the relay off the internet, and a new zone gets other nameservers.
  lifecycle {
    prevent_destroy = true
  }
}

# The site, served by GitHub Pages: its four addresses at the apex, as GitHub's docs list them, and www pointing at the
# organization's Pages host, which GitHub redirects to the apex.
resource "aws_route53_record" "site_a" {
  zone_id = aws_route53_zone.getroundhouse.zone_id
  name    = "getroundhouse.dev"
  type    = "A"
  ttl     = 3600
  records = ["185.199.108.153", "185.199.109.153", "185.199.110.153", "185.199.111.153"]
}

resource "aws_route53_record" "site_aaaa" {
  zone_id = aws_route53_zone.getroundhouse.zone_id
  name    = "getroundhouse.dev"
  type    = "AAAA"
  ttl     = 3600
  records = ["2606:50c0:8000::153", "2606:50c0:8001::153", "2606:50c0:8002::153", "2606:50c0:8003::153"]
}

resource "aws_route53_record" "site_www" {
  zone_id = aws_route53_zone.getroundhouse.zone_id
  name    = "www.getroundhouse.dev"
  type    = "CNAME"
  ttl     = 3600
  records = ["getroundhouse.github.io"]
}

output "nameservers" {
  description = "The zone's nameservers, which the domain's registration names"
  value       = aws_route53_zone.getroundhouse.name_servers
}
