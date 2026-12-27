# The account the relay's and the gateway's machines are in, with its API key from secrets.enc.yaml.
provider "vultr" {
  api_key = local.secrets["vultr_api_key"]
}
