import { NextResponse } from "next/server";
import { placeOrder } from "@/ordering/infrastructure/assembly";

export const proxy = () => (placeOrder ? NextResponse.next() : NextResponse.error());
