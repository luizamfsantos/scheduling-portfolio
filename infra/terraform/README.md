# Terraform

The API on Cloud Run, its image repository, two service accounts, keyless
deploys from GitHub Actions and a monthly budget alert.

| File | Contents |
|---|---|
| `main.tf` | APIs, Artifact Registry, runtime account, Cloud Run service |
| `github.tf` | Workload Identity Federation and the deployer account |
| `budget.tf` | Budget alert |

## Bootstrap (once)

You need an existing project, Terraform, gcloud, and rights to administer the
project and to create budgets on its billing account. Run from the repository
root:

```sh
PROJECT=scheduling-portfolio
BILLING=XXXXXX-XXXXXX-XXXXXX   # gcloud billing accounts list
BUCKET=$PROJECT-tfstate        # bucket names are global

gcloud auth login
gcloud auth application-default login   # the credentials Terraform uses
gcloud config set project $PROJECT
gcloud billing projects link $PROJECT --billing-account $BILLING

# Needed before Terraform can manage the other APIs.
gcloud services enable serviceusage.googleapis.com \
    cloudresourcemanager.googleapis.com storage.googleapis.com

# The state bucket is made by hand: Terraform cannot store state in a bucket it
# has not created yet. Versioning allows recovering an earlier state.
gcloud storage buckets create gs://$BUCKET --location us-central1 \
    --uniform-bucket-level-access --public-access-prevention
gcloud storage buckets update gs://$BUCKET --versioning

cd infra/terraform
cp terraform.tfvars.example terraform.tfvars   # then edit it
terraform init -backend-config="bucket=$BUCKET"
terraform plan -out=tfplan
terraform apply tfplan
```

A newly enabled API can take a few minutes to work. If the apply fails for that
reason, plan and apply again.

Keep the bucket private to project administrators. It is not managed by this
configuration.

## Connect GitHub

After the apply, set the repository variables (none is secret), deploy, and
rebuild the frontend with the API's address:

```sh
terraform output -json github_variables |
    jq -r 'to_entries[] | "\(.key) \(.value)"' |
    while read -r name value; do gh variable set "$name" --body "$value"; done
gh workflow run deploy-api.yml   # once the workflow is on main
gh run watch
gh variable set SCHEDULING_API_URL --body "$(terraform output -raw api_url)"
gh workflow run pages.yml
```

Until the first deploy the service runs Google's `hello` sample. Later,
`.github/workflows/deploy-api.yml` deploys every push to `main` that changes the
API. Terraform ignores the image; it manages everything else about the service,
so change settings here, not with `gcloud`.

## Sizing

From [the benchmarks](../../benchmarks/report.md), for instances within
`data/limits.json`, and from
runs on Cloud Run:

| Setting | Value | Reason |
|---|---|---|
| CPU | 1 | HiGHS runs on one thread, so a second vCPU would not speed up a solve |
| Memory | 1 GiB | Peak 380 MB at 120 jobs; 512 MiB would be tight |
| HiGHS time limit | 10 s | At 5 s, large instances got no schedule on Cloud Run |
| Request timeout | 30 s | The API gives up on a solve at 25 s and on a request at 28 s; the frontend at 30 s |
| Solves at once | 1 | Each can use several hundred MB and the one CPU |
| Request concurrency | 8 | Lets `/health` answer, and extra solves get 429, during a solve |
| Instances | 0 to 1 | No cost when idle; bounds the cost under load |

The job limit is 90 for the same reason. A local check of the API
image (arm64, 1 vCPU, 1 GiB) with 120-job instances of the longest duration
peaked at 423 MiB. HiGHS found no schedule for those, and answered `unknown`.

## Access

The service is public: anyone can call it, and CORS only restricts browsers.
The runtime account has no roles. The deployer can push to this repository of
images, deploy this service and run it as the runtime account. Only
`deploy-api.yml` on `main` can act as the deployer.

## Cost

Within Cloud Run's free tier (180,000 vCPU-seconds, about 18,000 ten-second
solves a month) the expected bill is zero. One instance busy all month would
cost about US$65 at us-central1 list prices (December 2026), plus requests and
data sent. The budget sends email to the billing administrators at 50%, 90% and
100%; **it does not stop spending**. To stop the service, remove the
`allUsers` invoker.

## Removing

Set `deletion_protection = false` on the service and apply, then
`terraform destroy`. A deleted identity pool keeps its name for 30 days.
