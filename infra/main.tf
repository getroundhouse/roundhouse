# Roundhouse's infrastructure and the repository's Actions settings, applied by hand as README.md describes.
terraform {
  # state.tf makes the bucket, so the first apply keeps its state locally.
  backend "s3" {
    bucket       = "roundhouse-terraform-state-752393545121-us-east-2-an"
    key          = "infra/terraform.tfstate"
    region       = "us-east-2"
    use_lockfile = true
  }

  required_providers {
    acme = {
      source  = "vancluever/acme"
      version = "3.8.1"
    }
    aws = {
      source  = "hashicorp/aws"
      version = "6.75.0"
    }
    b2 = {
      source  = "Backblaze/b2"
      version = "0.15.0"
    }
    bunnynet = {
      source  = "BunnyWay/bunnynet"
      version = "0.21.1"
    }
    github = {
      source  = "integrations/github"
      version = "6.13.0"
    }
    sops = {
      source  = "carlpett/sops"
      version = "1.4.1"
    }
    tls = {
      source  = "hashicorp/tls"
      version = "4.4.2"
    }
    vultr = {
      source  = "vultr/vultr"
      version = "2.34.1"
    }
  }
}
