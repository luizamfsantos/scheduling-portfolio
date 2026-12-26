terraform {
  required_version = ">= 1.9"

  required_providers {
    google = {
      source  = "hashicorp/google"
      version = "~> 8.12"
    }
  }

  # The bucket is passed to `terraform init`; see README.md.
  backend "gcs" {
    prefix = "api"
  }
}

provider "google" {
  project = var.project_id
  region  = var.region
}

# The Budgets API rejects a user's own credentials unless a quota project is named.
provider "google" {
  alias                 = "billing"
  project               = var.project_id
  billing_project       = var.project_id
  user_project_override = true
}
