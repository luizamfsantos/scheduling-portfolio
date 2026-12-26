variable "project_id" {
  description = "Existing GCP project, with billing linked."
  type        = string
}

variable "billing_account" {
  description = "Billing account ID that pays for the project, as XXXXXX-XXXXXX-XXXXXX."
  type        = string
}

variable "region" {
  description = "Region of the service and the image repository. us-central1 is in the cheapest price tier."
  type        = string
  default     = "us-central1"
}

variable "budget_amount" {
  description = "Monthly budget, in whole units of the billing account's currency."
  type        = number
  default     = 25
}

variable "allowed_origin" {
  description = "The one origin allowed by CORS: the GitHub Pages site, without a path."
  type        = string
  default     = "https://luizamfsantos.github.io"
}

variable "github_repository" {
  description = "Repository allowed to deploy, as owner/name."
  type        = string
  default     = "luizamfsantos/scheduling-portfolio"
}

# Numeric IDs, unlike names, cannot be taken over after a rename or deletion:
# gh api repos/OWNER/NAME --jq '.id, .owner.id'
variable "github_repository_id" {
  description = "Numeric ID of the repository."
  type        = string
  default     = "1511206082"
}

variable "github_owner_id" {
  description = "Numeric ID of the repository's owner."
  type        = string
  default     = "59169172"
}
