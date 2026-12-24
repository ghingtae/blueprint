import { CheckoutForm } from "@/ordering/adapter/inbound/CheckoutForm";

export default async function Page({ params }: { params: Promise<{ id: string }> }) {
  return <CheckoutForm id={(await params).id} />;
}
